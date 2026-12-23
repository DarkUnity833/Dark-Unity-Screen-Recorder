@echo off
chcp 65001 >nul
cd /d "%~dp0"
cargo build --release || goto :fail

set "ISCC=ISCC.exe"
where ISCC.exe >nul 2>nul && goto :pack
set "ISCC=%ProgramFiles(x86)%\Inno Setup 6\ISCC.exe"
if exist "%ISCC%" goto :pack
set "ISCC=%LocalAppData%\Programs\Inno Setup 6\ISCC.exe"
if exist "%ISCC%" goto :pack
echo ISCC.exe не найден. Добавьте папку Inno Setup в PATH.
goto :fail

:pack
"%ISCC%" installer.iss || goto :fail
echo.
echo Готово: установщик лежит в папке dist
pause
exit /b 0

:fail
pause
exit /b 1
