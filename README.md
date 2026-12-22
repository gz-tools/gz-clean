# GZ Clean

**A light, fast and good-looking disk cleaner and uninstaller for Windows.**
**Limpiador de disco y desinstalador ligero, rápido y bonito para Windows.**

[English](#english) · [Español](#español)

![Space](docs/space.png)

---

## English

GZ Clean brings together, in one small `.exe` of a few megabytes, what usually takes several heavy programs:

| Tab | What it does |
| --- | --- |
| **Space** | Scans a whole drive in seconds by reading the NTFS Master File Table directly, then shows it as interactive rings. Hover a segment to see what it is and click it to zoom in. You can open the file's location or send it to the Recycle Bin. |
| **Clean up** | Finds safe things to delete: Recycle Bin, temporary files, browser caches, Windows Update downloads, error reports and thumbnails. It never touches your passwords or personal folders. If you tick **Old downloads**, whatever you have not used in Downloads for 3 months goes to the Recycle Bin. |
| **Programs** | Lists desktop and Microsoft Store apps with sizes and icons. Uninstall several at once, quietly when the installer allows it (MSI, Inno Setup, NSIS, Store). Afterwards GZ Clean looks for leftover folders and registry keys. If an uninstaller is missing or fails, **Force removal** deletes what is left of the program, including its entry in Windows' list, like Bulk Crap Uninstaller does. |
| **Startup** | Turns on and off the programs that start with Windows, the same way Task Manager does. |
| **Duplicates** | Finds identical files (size → quick hash → full BLAKE3 hash) and keeps the original (oldest) copy of each, or the newest if you prefer. |
| **Settings** | Language (English / Spanish, following Windows by default), theme (follows Windows light/dark), restore point before uninstalling, quiet uninstall and **Check for updates**. |

<p>
  <img src="docs/programs.png" width="49%" alt="Programs">
  <img src="docs/clean.png" width="49%" alt="Clean up">
</p>

### Download

Go to [Releases](https://github.com/gz-tools/gz-clean/releases) and pick one:

- `gz-clean-X.Y.Z-x64.msi`: installer with a Start Menu shortcut. Uninstall it from Windows Settings like any other app.
- `gz-clean-X.Y.Z-portable.exe`: a single file you can run from anywhere, with no installation.

Windows 10 or 11, 64-bit.

### Why does it ask for administrator rights?

- To read the NTFS Master File Table (`\\.\C:`). This is what makes a full-drive scan take seconds instead of minutes. Without admin rights GZ Clean falls back to a normal (parallel) folder walk.
- To uninstall programs installed for all users, clean `C:\Windows\Temp` and the Windows Update cache, and create restore points.

GZ Clean has no telemetry and runs no background service. It only connects to GitHub to look for a new version (when it opens and every 6 hours while it is open). When there is one, it downloads it, checks it against the release's `SHA256SUMS.txt`, and installs it as soon as nothing is running. Then it opens again by itself.

### Safety

- Files deleted from **Space** and **Duplicates** go to the **Recycle Bin**.
- Before uninstalling, GZ Clean can create a **System Restore point**.
- Leftovers are sorted by confidence. Only the safe ones are pre-selected, and system folders (Windows, Program Files, Common Files, Microsoft, …) are never offered.
- Registry keys are exported to a `.reg` backup before they are deleted (`%APPDATA%\gz-clean\registry-backups`).

### Building from source

You need [Rust](https://rustup.rs) (stable) on Windows.

```sh
git clone https://github.com/gz-tools/gz-clean
cd gz-clean
cargo build --release      # target\release\gz-clean.exe
cargo test
```

The UI is built with [Slint](https://slint.dev). Most of the code also builds on Linux, where it uses demo data for the Windows-only parts, so you can work on the interface there:

```sh
GZ_CLEAN_DEMO=1 cargo run           # demo programs and startup entries
GZ_CLEAN_DARK=1 cargo run           # force the dark theme
```

To test the MFT parser on Linux, build an NTFS image with `scripts/make-ntfs-image.sh` and run `GZ_NTFS_IMAGE=path/to/image cargo test`.

#### Translations

UI strings use Slint's `@tr(...)`. The Spanish catalogue is `lang/es/LC_MESSAGES/gz-clean.po`, generated from `scripts/es.py`. `python3 scripts/extract-strings.py` lists any string that is missing a translation.

#### Releases

Push a tag such as `v0.1.0`. The [release workflow](.github/workflows/release.yml) builds the portable `.exe` and the MSI (WiX 5), then publishes both with SHA-256 checksums.

### Project layout

```
src/scan/        MFT reader and fallback parallel walker
src/tree.rs      compact file tree
src/sunburst.rs  ring layout, hit testing, colours
src/cleaner.rs   cleanup categories
src/programs/    registry + Store listing, uninstall commands, leftovers
src/startup.rs   startup entries
src/dupes.rs     duplicate finder
src/app/         glue between the logic and the UI
ui/              Slint interface
```

### License

[MIT](LICENSE). Icons from [Lucide](https://lucide.dev) (ISC, see `ui/icons/LICENSE-lucide.txt`). Font [Gabarito](https://github.com/naipefoundry/gabarito) (SIL OFL 1.1, see `ui/fonts/LICENSE-gabarito.txt`).

---

## Español

GZ Clean reúne en un solo `.exe` de pocos megas lo que normalmente necesita varios programas pesados:

| Pestaña | Qué hace |
| --- | --- |
| **Espacio** | Analiza un disco entero en segundos leyendo directamente la tabla maestra de archivos (MFT) de NTFS, y lo muestra en anillos interactivos. Pasa el ratón por un segmento para ver qué es y haz clic para entrar. Puedes abrir su ubicación o mandarlo a la Papelera. |
| **Limpieza** | Encuentra lo que se puede borrar sin riesgo: Papelera, archivos temporales, caché de navegadores, descargas de Windows Update, informes de errores y miniaturas. Nunca toca tus contraseñas ni tus carpetas personales. Si marcas **Descargas antiguas**, lo que no usas en Descargas desde hace 3 meses va a la Papelera. |
| **Programas** | Lista los programas de escritorio y de Microsoft Store con su tamaño e icono. Desinstala varios a la vez, en silencio cuando el instalador lo permite (MSI, Inno Setup, NSIS, Store). Después busca carpetas y claves del registro que hayan quedado. Si falta el desinstalador o falla, **Quitar a la fuerza** borra lo que quede del programa, incluida su entrada en la lista de Windows, como hace Bulk Crap Uninstaller. |
| **Inicio** | Activa o desactiva los programas que arrancan con Windows, igual que el Administrador de tareas. |
| **Duplicados** | Encuentra archivos idénticos (tamaño → hash rápido → hash BLAKE3 completo) y conserva el original (la copia más antigua) de cada uno, o la más reciente si lo prefieres. |
| **Ajustes** | Idioma (español / inglés, sigue a Windows por defecto), tema (sigue el modo claro/oscuro de Windows), punto de restauración antes de desinstalar, desinstalación silenciosa y **Buscar actualizaciones**. |

![Espacio en modo oscuro](docs/space-dark-es.png)

### Descarga

En [Releases](https://github.com/gz-tools/gz-clean/releases) elige:

- `gz-clean-X.Y.Z-x64.msi`: instalador con acceso directo en el menú Inicio. Se desinstala desde Configuración de Windows como cualquier otra app.
- `gz-clean-X.Y.Z-portable.exe`: un único archivo que se ejecuta desde cualquier sitio, sin instalar nada.

Windows 10 u 11 de 64 bits.

### ¿Por qué pide permisos de administrador?

- Para leer la MFT de NTFS (`\\.\C:`). Por eso un disco entero se analiza en segundos en vez de minutos. Sin permisos de administrador usa un recorrido normal (en paralelo) de carpetas.
- Para desinstalar programas instalados para todos los usuarios, limpiar `C:\Windows\Temp` y la caché de Windows Update, y crear puntos de restauración.

GZ Clean no tiene telemetría y no deja ningún servicio en segundo plano. Solo se conecta a GitHub para ver si hay versión nueva (al abrirse y cada 6 horas mientras está abierto). Si la hay, la descarga, la comprueba con el `SHA256SUMS.txt` de la versión publicada y la instala en cuanto no haya nada en marcha. Después se vuelve a abrir solo.

### Seguridad

- Lo que borras desde **Espacio** y **Duplicados** va a la **Papelera**.
- Antes de desinstalar puede crear un **punto de restauración del sistema**.
- Los restos se ordenan por confianza. Solo se marcan los seguros, y nunca se ofrecen carpetas del sistema (Windows, Program Files, Common Files, Microsoft…).
- Las claves del registro se exportan a un `.reg` de copia antes de borrarlas (`%APPDATA%\gz-clean\registry-backups`).

### Compilar

Necesitas [Rust](https://rustup.rs) (stable) en Windows:

```sh
git clone https://github.com/gz-tools/gz-clean
cd gz-clean
cargo build --release      # target\release\gz-clean.exe
```

En Linux compila con datos de demostración (`GZ_CLEAN_DEMO=1 cargo run`) para trabajar en la interfaz.

### Licencia

[MIT](LICENSE).
