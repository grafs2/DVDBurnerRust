@echo off
rem DVDBurnerRust starten: alle Argumente gehen an `burner`.
rem   start.bat drives
rem   start.bat dvd --title Ferien -o ferien.iso "C:\Videos\*.mp4"
rem   start.bat burn --drive D: --verify ferien.iso
rem Ohne Argumente (z. B. Doppelklick): Hilfe und Tool-Check, Fenster bleibt offen.

setlocal
cd /d "%~dp0"

if "%~1"=="" (
    cargo run -q -p burner-cli -- --help
    echo.
    cargo run -q -p burner-cli -- doctor
    echo.
    pause
    exit /b 0
)

cargo run -q -p burner-cli -- %*
exit /b %ERRORLEVEL%
