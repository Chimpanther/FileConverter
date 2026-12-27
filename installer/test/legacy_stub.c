/* Stands in for the 2.2.0 FileConverter.exe: records how it was called. */
#include <stdio.h>
#include <windows.h>

int main(void)
{
    FILE *log = fopen("C:\\users\\Public\\legacy-stub.log", "a");
    if (log) {
        fprintf(log, "%s\n", GetCommandLineA());
        fclose(log);
    }
    return 0;
}
