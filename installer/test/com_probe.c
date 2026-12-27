/* Creates the registered shell extension the way Explorer does: by CLSID. */
#define COBJMACROS
#include <initguid.h>
#include <shlobj.h>
#include <stdio.h>

DEFINE_GUID(CLSID_FileConverter, 0xaf9b72b5, 0xf4e4, 0x44b0, 0xa3, 0xd9, 0xb5, 0x5b, 0x74, 0x8e, 0xfe, 0x90);

int main(void)
{
    IShellExtInit *init = NULL;
    IContextMenu *menu = NULL;
    HRESULT result;

    if (FAILED(CoInitialize(NULL)))
        return 2;
    result = CoCreateInstance(&CLSID_FileConverter, NULL, CLSCTX_INPROC_SERVER,
                              &IID_IShellExtInit, (void **)&init);
    if (SUCCEEDED(result))
        result = IShellExtInit_QueryInterface(init, &IID_IContextMenu, (void **)&menu);
    printf("0x%08lx\n", (unsigned long)result);
    if (menu)
        IContextMenu_Release(menu);
    if (init)
        IShellExtInit_Release(init);
    CoUninitialize();
    return SUCCEEDED(result) ? 0 : 1;
}
