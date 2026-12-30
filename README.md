# Discovery

Kétpaneles fájlkezelő Windowsra, Rustban, a Total Commander kezelésével.

- Másolás, áthelyezés és törlés; áthelyezéskor az eredeti csak bájtról bájtra egyező másolat után törlődik
- ZIP és 7z: megnyitás mappaként, tömörítés, önkicsomagoló készítése
- Nézőke (F3): Office, PDF, DXF, Pages, Numbers, Keynote, szöveg, hexa
- Felhőmappák: iCloud, OneDrive, Google Drive, MEGA, Dropbox
- GitHub-tárolók böngészése (Ctrl+G), csak olvasásra

Az Office- és PDF-nézethez a gépre telepített Windows-előnézet kell.

## Fordítás

Windows, Rust (MSVC):

```
cargo test
cargo build --release
```

A telepítő maga a program: a `Discovery.exe` másolata `Discovery_telepito.exe` néven.