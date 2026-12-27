//! What the original asks Word, Excel and PowerPoint to do.
//!
//! The calls go through [`ComObject`] so that their order and constants can be
//! checked without Office. No security setting (`AutomationSecurity`,
//! `DisplayAlerts`) is touched, because neither the original nor NetOffice
//! touches any.

use fc_core::OfficeApp;

/// What NetOffice reports for any failed call (its default exception handling
/// replaces the COM message), and so what the original shows on the job.
const CALL_FAILED: &str = "See inner exception(s) for details.";

const WD_STATISTIC_PAGES: i32 = 2;
const WD_EXPORT_FORMAT_PDF: i32 = 17;
const WD_EXPORT_OPTIMIZE_FOR_PRINT: i32 = 0;
const WD_EXPORT_ALL_DOCUMENT: i32 = 0;
const WD_EXPORT_DOCUMENT_CONTENT: i32 = 0;
const WD_EXPORT_CREATE_HEADING_BOOKMARKS: i32 = 1;
const WD_DO_NOT_SAVE_CHANGES: i32 = 0;
const XL_TYPE_PDF: i32 = 0;
const PP_FIXED_FORMAT_TYPE_PDF: i32 = 2;
const MSO_TRUE: i32 = -1;
const MSO_FALSE: i32 = 0;

/// An argument of a late-bound call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arg<'a> {
    Text(&'a str),
    Int(i32),
    Bool(bool),
    /// An optional parameter left out.
    Missing,
}

/// A COM call failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ComFailure;

/// The late-bound calls the flows need.
pub(crate) trait ComObject: Sized {
    fn call(&self, method: &str, args: &[Arg<'_>]) -> Result<(), ComFailure>;
    fn call_object(&self, method: &str, args: &[Arg<'_>]) -> Result<Option<Self>, ComFailure>;
    fn call_integer(&self, method: &str, args: &[Arg<'_>]) -> Result<i32, ComFailure>;
    fn property(&self, name: &str, args: &[Arg<'_>]) -> Result<Option<Self>, ComFailure>;
    fn integer_property(&self, name: &str) -> Result<i32, ComFailure>;
    fn set_property(&self, name: &str, value: Arg<'_>) -> Result<(), ComFailure>;
    /// The interface name from the object's type information.
    fn type_name(&self) -> Option<String>;
}

/// A property that must hold an object.
fn child<O: ComObject>(parent: &O, name: &str, args: &[Arg<'_>]) -> Result<O, ComFailure> {
    parent.property(name, args)?.ok_or(ComFailure)
}

fn prog_id(app: OfficeApp) -> &'static str {
    match app {
        OfficeApp::Word => "Word.Application",
        OfficeApp::Excel => "Excel.Application",
        OfficeApp::PowerPoint => "PowerPoint.Application",
    }
}

/// Starts the application, hidden. PowerPoint cannot be hidden this way; its
/// presentation is opened without a window instead.
fn start<O: ComObject>(app: OfficeApp, launch: impl FnOnce(&str) -> Option<O>) -> Option<O> {
    let application = launch(prog_id(app))?;
    if app != OfficeApp::PowerPoint {
        application.set_property("Visible", Arg::Bool(false)).ok()?;
    }
    Some(application)
}

/// Opens `input` read only. `None` when the application returns no document.
fn open<O: ComObject>(
    app: OfficeApp,
    application: &O,
    input: &str,
) -> Result<Option<O>, ComFailure> {
    let read_only = [Arg::Text(input), Arg::Missing, Arg::Bool(true)];
    let presentation = [
        Arg::Text(input),
        Arg::Int(MSO_TRUE),
        Arg::Int(MSO_FALSE),
        Arg::Int(MSO_FALSE),
    ];
    let (collection, args): (&str, &[Arg<'_>]) = match app {
        OfficeApp::Word => ("Documents", &read_only),
        OfficeApp::Excel => ("Workbooks", &read_only),
        OfficeApp::PowerPoint => ("Presentations", &presentation),
    };
    child(application, collection, &[])?.call_object("Open", args)
}

fn close<O: ComObject>(app: OfficeApp, document: &O) -> Result<(), ComFailure> {
    let args: &[Arg<'_>] = match app {
        OfficeApp::Word => &[Arg::Int(WD_DO_NOT_SAVE_CHANGES)],
        OfficeApp::Excel => &[Arg::Bool(false)],
        OfficeApp::PowerPoint => &[],
    };
    document.call("Close", args)
}

fn count<O: ComObject>(app: OfficeApp, document: &O) -> Result<i32, ComFailure> {
    match app {
        OfficeApp::Word => {
            document.call_integer("ComputeStatistics", &[Arg::Int(WD_STATISTIC_PAGES)])
        }
        OfficeApp::Excel => {
            let sheets = child(document, "Sheets", &[])?;
            // Assigned rather than summed: the last worksheet wins. Chart and
            // dialog sheets are skipped.
            let mut pages = 0;
            for index in 1..=sheets.integer_property("Count")? {
                let sheet = child(&sheets, "Item", &[Arg::Int(index)])?;
                let is_worksheet = sheet
                    .type_name()
                    .is_some_and(|name| name.trim_start_matches('_') == "Worksheet");
                if is_worksheet {
                    let setup = child(&sheet, "PageSetup", &[])?;
                    pages = child(&setup, "Pages", &[])?.integer_property("Count")?;
                }
            }
            Ok(pages)
        }
        OfficeApp::PowerPoint => child(document, "Slides", &[])?.integer_property("Count"),
    }
}

/// Number of pages the export to images will produce; 1 when the application
/// cannot be started.
pub(crate) fn page_count<O: ComObject>(
    app: OfficeApp,
    input: &str,
    launch: impl FnOnce(&str) -> Option<O>,
) -> Result<usize, String> {
    let Some(application) = start(app, launch) else {
        return Ok(1);
    };
    let pages = open(app, &application, input).and_then(|document| {
        let Some(document) = document else {
            return Ok(1);
        };
        let pages = count(app, &document)?;
        // The original keeps the document open for the export that follows;
        // here the export starts its own instance. A failure to close does not
        // spoil a count already obtained.
        let _ = close(app, &document);
        Ok(pages)
    });
    let _ = application.call("Quit", &[]);
    pages
        .map(|pages| usize::try_from(pages).unwrap_or_default())
        .map_err(|ComFailure| CALL_FAILED.to_owned())
}

/// Exports `input` to `output` and quits the application.
///
/// The error is empty when the application could not be used at all.
pub(crate) fn export_pdf<O: ComObject>(
    app: OfficeApp,
    input: &str,
    output: &str,
    launch: impl FnOnce(&str) -> Option<O>,
) -> Result<(), String> {
    let Some(application) = start(app, launch) else {
        return Err(String::new());
    };
    let result = export_document(app, &application, input, output);
    if result.is_err() {
        // The job already failed; there is nothing to add if quitting does too.
        let _ = application.call("Quit", &[]);
    }
    result
}

fn export_document<O: ComObject>(
    app: OfficeApp,
    application: &O,
    input: &str,
    output: &str,
) -> Result<(), String> {
    let failed = |ComFailure| CALL_FAILED.to_owned();
    let document = open(app, application, input)
        .map_err(failed)?
        .ok_or_else(String::new)?;
    export(app, &document, output)
        .and_then(|()| close(app, &document))
        .and_then(|()| application.call("Quit", &[]))
        .map_err(failed)
}

fn export<O: ComObject>(app: OfficeApp, document: &O, output: &str) -> Result<(), ComFailure> {
    let output = Arg::Text(output);
    match app {
        OfficeApp::Word => {
            document.call("Activate", &[])?;
            document.call(
                "ExportAsFixedFormat",
                &[
                    output,
                    Arg::Int(WD_EXPORT_FORMAT_PDF),
                    // OpenAfterExport.
                    Arg::Bool(false),
                    Arg::Int(WD_EXPORT_OPTIMIZE_FOR_PRINT),
                    Arg::Int(WD_EXPORT_ALL_DOCUMENT),
                    // From, To.
                    Arg::Int(1),
                    Arg::Int(1),
                    Arg::Int(WD_EXPORT_DOCUMENT_CONTENT),
                    // IncludeDocProps, KeepIRM.
                    Arg::Bool(true),
                    Arg::Bool(true),
                    Arg::Int(WD_EXPORT_CREATE_HEADING_BOOKMARKS),
                    // DocStructureTags.
                    Arg::Bool(true),
                ],
            )
        }
        OfficeApp::Excel => {
            document.call("Activate", &[])?;
            document.call("ExportAsFixedFormat", &[Arg::Int(XL_TYPE_PDF), output])
        }
        OfficeApp::PowerPoint => document.call(
            "ExportAsFixedFormat",
            &[output, Arg::Int(PP_FIXED_FORMAT_TYPE_PDF)],
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    /// Records every call. Objects are named by the path that produced them.
    #[derive(Debug, Clone)]
    struct Fake {
        path: String,
        log: Rc<RefCell<Vec<String>>>,
        /// A call whose description ends with this fails.
        failing: Option<&'static str>,
    }

    impl Fake {
        fn new(failing: Option<&'static str>) -> Self {
            Self {
                path: "app".into(),
                log: Rc::default(),
                failing,
            }
        }

        fn record(&self, name: &str, args: &[Arg<'_>]) -> Result<Self, ComFailure> {
            let args: Vec<String> = args
                .iter()
                .map(|arg| match arg {
                    Arg::Text(text) => format!("'{text}'"),
                    Arg::Int(number) => number.to_string(),
                    Arg::Bool(flag) => flag.to_string(),
                    Arg::Missing => "_".into(),
                })
                .collect();
            let path = format!("{}.{name}({})", self.path, args.join(","));
            self.log.borrow_mut().push(path.clone());
            if self.failing.is_some_and(|failing| path.contains(failing)) {
                return Err(ComFailure);
            }
            Ok(Self {
                path,
                log: Rc::clone(&self.log),
                failing: self.failing,
            })
        }

        /// The calls, without the path of the object each was made on.
        fn calls(&self) -> Vec<String> {
            self.log
                .borrow()
                .iter()
                .map(|path| {
                    let start = path
                        .match_indices(").")
                        .map(|(index, _)| index + 2)
                        .last()
                        .unwrap_or("app.".len());
                    path[start..].to_owned()
                })
                .collect()
        }
    }

    impl ComObject for Fake {
        fn call(&self, method: &str, args: &[Arg<'_>]) -> Result<(), ComFailure> {
            self.record(method, args).map(drop)
        }

        fn call_object(&self, method: &str, args: &[Arg<'_>]) -> Result<Option<Self>, ComFailure> {
            self.record(method, args).map(Some)
        }

        fn call_integer(&self, method: &str, args: &[Arg<'_>]) -> Result<i32, ComFailure> {
            self.record(method, args).map(|_| 7)
        }

        fn property(&self, name: &str, args: &[Arg<'_>]) -> Result<Option<Self>, ComFailure> {
            self.record(name, args).map(Some)
        }

        fn integer_property(&self, name: &str) -> Result<i32, ComFailure> {
            let object = self.record(name, &[])?;
            // Three sheets; a sheet's page count is its index; four slides.
            Ok(if object.path.contains("Sheets().Count") {
                3
            } else if let Some((_, after)) = object.path.split_once("Item(") {
                after[..1].parse().expect("sheet index")
            } else {
                4
            })
        }

        fn set_property(&self, name: &str, value: Arg<'_>) -> Result<(), ComFailure> {
            self.record(&format!("set {name}"), &[value]).map(drop)
        }

        fn type_name(&self) -> Option<String> {
            // The third sheet is a chart.
            let name = if self.path.ends_with("Item(3)") {
                "_Chart"
            } else {
                "_Worksheet"
            };
            Some(name.into())
        }
    }

    fn launch(fake: &Fake) -> impl FnOnce(&str) -> Option<Fake> {
        let fake = fake.clone();
        move |prog_id| {
            fake.log.borrow_mut().push(format!("app.create {prog_id}"));
            Some(fake)
        }
    }

    fn exported(app: OfficeApp) -> Vec<String> {
        let fake = Fake::new(None);
        export_pdf(app, "in", "out", launch(&fake)).expect("export");
        fake.calls()
    }

    #[test]
    fn word_export_calls() {
        assert_eq!(
            exported(OfficeApp::Word),
            [
                "create Word.Application",
                "set Visible(false)",
                "Documents()",
                "Open('in',_,true)",
                "Activate()",
                "ExportAsFixedFormat('out',17,false,0,0,1,1,0,true,true,1,true)",
                "Close(0)",
                "Quit()",
            ]
        );
    }

    #[test]
    fn excel_export_calls() {
        assert_eq!(
            exported(OfficeApp::Excel),
            [
                "create Excel.Application",
                "set Visible(false)",
                "Workbooks()",
                "Open('in',_,true)",
                "Activate()",
                "ExportAsFixedFormat(0,'out')",
                "Close(false)",
                "Quit()",
            ]
        );
    }

    #[test]
    fn powerpoint_export_calls() {
        assert_eq!(
            exported(OfficeApp::PowerPoint),
            [
                "create PowerPoint.Application",
                "Presentations()",
                "Open('in',-1,0,0)",
                "ExportAsFixedFormat('out',2)",
                "Close()",
                "Quit()",
            ]
        );
    }

    #[test]
    fn word_and_slide_counts() {
        let word = Fake::new(None);
        assert_eq!(page_count(OfficeApp::Word, "in", launch(&word)), Ok(7));
        assert_eq!(
            word.calls()[4..],
            ["ComputeStatistics(2)", "Close(0)", "Quit()"]
        );

        let slides = Fake::new(None);
        assert_eq!(
            page_count(OfficeApp::PowerPoint, "in", launch(&slides)),
            Ok(4)
        );
        assert_eq!(
            slides.calls()[3..],
            ["Slides()", "Count()", "Close()", "Quit()"]
        );
    }

    #[test]
    fn excel_count_is_that_of_the_last_worksheet() {
        let fake = Fake::new(None);
        // Sheet 2 is the last worksheet; sheet 3 is a chart.
        assert_eq!(page_count(OfficeApp::Excel, "in", launch(&fake)), Ok(2));
        let calls = fake.calls();
        assert!(!calls.iter().any(|call| call == "Activate()"));
        assert_eq!(
            calls.iter().filter(|call| *call == "PageSetup()").count(),
            2
        );
    }

    #[test]
    fn unavailable_application() {
        assert_eq!(page_count(OfficeApp::Word, "in", |_| None::<Fake>), Ok(1));
        assert_eq!(
            export_pdf(OfficeApp::Word, "in", "out", |_| None::<Fake>),
            Err(String::new())
        );
        // Failing to hide it is part of starting it.
        let fake = Fake::new(Some("set Visible(false)"));
        assert_eq!(
            export_pdf(OfficeApp::Excel, "in", "out", launch(&fake)),
            Err(String::new())
        );
    }

    #[test]
    fn a_failed_call_quits_and_reports_the_netoffice_message() {
        for failing in ["Open(", "ExportAsFixedFormat", "Close("] {
            let fake = Fake::new(Some(failing));
            assert_eq!(
                export_pdf(OfficeApp::Word, "in", "out", launch(&fake)),
                Err(CALL_FAILED.to_owned()),
                "{failing}"
            );
            assert_eq!(fake.calls().last().map(String::as_str), Some("Quit()"));
        }
        let fake = Fake::new(Some("Open("));
        assert_eq!(
            page_count(OfficeApp::Word, "in", launch(&fake)),
            Err(CALL_FAILED.to_owned())
        );
        assert_eq!(fake.calls().last().map(String::as_str), Some("Quit()"));
    }
}
