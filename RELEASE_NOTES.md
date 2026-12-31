Kotoba Live 0.2.3 — what's new

- The app now launches on a clean Windows installation: the Microsoft Visual C++ runtime DLLs it needs (MSVCP140, VCRUNTIME140) are bundled next to kotoba-live.exe, so the Visual C++ Redistributable no longer has to be installed separately.
- Windows system-audio capture now survives playback transitions: the transient WASAPI discontinuities reported when a video starts, pauses or seeks no longer abort the live session with “A buffer underrun or overrun occurred”.
- Automatic language detection now tells you when the speech is clearly in a language whose model is not installed (for example Japanese with only French/English packs), instead of silently running the wrong recogniser. The message names the language and links to the Models page.
- The Live page lists the installed languages that automatic detection can recognise.
- Everything from 0.2.2: Fuji Caption logo on the app, installer and uninstaller; real what's-new release notes in the GitHub release and in the in-app update card.
