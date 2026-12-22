# Spanish translations for the UI. Run `python3 scripts/es.py` to regenerate
# lang/es/LC_MESSAGES/gz-clean.po after adding strings.
import os, sys
sys.path.insert(0, os.path.dirname(__file__))
from importlib import import_module
extract = import_module("extract-strings")

ES = {
    "Space": "Espacio",
    "Clean up": "Limpieza",
    "Clean now": "Limpiar ahora",
    "Programs": "Programas",
    "Startup": "Inicio",
    "Duplicates": "Duplicados",
    "Settings": "Ajustes",
    "Type a program's name": "Escribe el nombre",
    "Broken": "Roto",
    "Broken programs": "Programas rotos",
    "More options": "Más opciones",
    "Change or repair": "Cambiar o reparar",
    "Search online": "Buscar en internet",
    "Force removal": "Quitar a la fuerza",
    "Uninstall {}?": "¿Desinstalar {}?",
    "The program will be removed from your computer.": "El programa se quitará del ordenador.",
    "The program will be removed from your computer. Windows also deletes the data kept inside the app, such as saved games.":
        "El programa se quitará del ordenador. Windows también borra los datos guardados dentro de la app, como las partidas.",
    "The programs will be removed from your computer, one after another.": "Los programas se quitarán del ordenador, uno detrás de otro.",
    "Its uninstaller is no longer there, so GZ Clean will look for what is left of it and you choose what to delete.":
        "Su desinstalador ya no está, así que GZ Clean buscará lo que queda de él y tú eliges qué borrar.",
    "Delete also what it leaves behind": "Borrar también todo lo que deje",
    "Folders, settings, shortcuts and registry keys. You see the list before anything is deleted.":
        "Carpetas, ajustes, accesos directos y claves del registro. Verás la lista antes de borrar nada.",
    "Force removal of {}?": "¿Quitar {} a la fuerza?",
    "GZ Clean does not run its uninstaller: it looks for its folders and registry keys, and for its entry in the list of installed programs, so you can delete them. Try the normal uninstall first.":
        "GZ Clean no usa su desinstalador: busca sus carpetas y claves del registro, y su entrada en la lista de programas instalados, para que puedas borrarlas. Prueba antes la desinstalación normal.",
    "Free up space safely. Your passwords and personal folders are not touched; old downloads, only if you tick them.":
        "Libera espacio de forma segura. Tus contraseñas y carpetas personales no se tocan; las descargas antiguas, solo si las marcas.",
    "Analyze to see how much space you can free.": "Analiza para ver cuánto espacio puedes liberar.",
    "Analyzing…": "Analizando…",
    "Cleaning…": "Limpiando…",
    "Selected: {}": "Seleccionado: {}",
    "Analyze": "Analizar",
    "Analyze again": "Volver a analizar",
    "Clean up now?": "¿Limpiar ahora?",
    "{} will be cleaned up.": "Se limpiarán {}.",
    "Old downloads go to the Recycle Bin; everything else is deleted for good.":
        "Las descargas antiguas van a la Papelera; lo demás se borra definitivamente.",
    "It is deleted for good, without going through the Recycle Bin.": "Se borra definitivamente, sin pasar por la Papelera.",
    "Close your browsers first so their cache can be removed.": "Cierra antes los navegadores para que se pueda borrar su caché.",
    "Close": "Cerrar",
    "Size": "Tamaño",
    "Show": "Mostrar",
    "Order": "Orden",
    "Cancel": "Cancelar",
    "Show in Explorer": "Mostrar en el Explorador",
    "Find identical files and keep just one copy. Program and Windows folders are never searched.":
        "Encuentra archivos idénticos y quédate con una sola copia. Nunca se buscan en las carpetas de programas ni de Windows.",
    "Search in": "Buscar en",
    "Change…": "Cambiar…",
    "Over 100 KB": "Más de 100 KB",
    "Over 1 MB": "Más de 1 MB",
    "Over 10 MB": "Más de 10 MB",
    "Over 100 MB": "Más de 100 MB",
    "Search": "Buscar",
    "Keep oldest": "Conservar el más antiguo",
    "Keep newest": "Conservar el más reciente",
    "Select none": "Quitar selección",
    "Look for duplicate files": "Busca archivos duplicados",
    "Choose a folder and press Search.": "Elige una carpeta y pulsa Buscar.",
    "No duplicates found": "No hay duplicados",
    "No two files over the chosen size are the same in this folder.": "En esta carpeta no hay dos archivos iguales por encima del tamaño elegido.",
    "Move to Recycle Bin": "Mover a la Papelera",
    "Move duplicates to the Recycle Bin?": "¿Mover los duplicados a la Papelera?",
    "At least one copy of every file is always kept.": "Siempre se conserva al menos una copia de cada archivo.",
    "Store": "Store",
    "Silent": "Silencioso",
    "Safe": "Seguro",
    "Probable": "Probable",
    "Check first": "Revisar",
    "Refresh": "Actualizar",
        "All programs": "Todos los programas",
    "Desktop programs": "Programas de escritorio",
    "Store apps": "Apps de la Store",
    "Sort by name": "Ordenar por nombre",
    "Sort by size": "Ordenar por tamaño",
    "Sort by date": "Ordenar por fecha",
    "Looking for installed programs…": "Buscando programas instalados…",
    "No programs found": "No se encontraron programas",
    "Try another search.": "Prueba con otra búsqueda.",
    "{} selected · {}": "Selección: {} · {}",
    "Uninstall": "Desinstalar",
    "If an uninstall window appears, follow its steps. GZ Clean waits for each program before starting the next one.":
        "Si aparece una ventana de desinstalación, sigue sus pasos. GZ Clean espera a que termine cada programa antes de empezar con el siguiente.",
    "Done": "Listo",
    "Leftovers found": "Restos encontrados",
    "Folders go to the Recycle Bin and registry keys are backed up before deletion, so you can undo this. Items marked \\\"Check first\\\" might belong to another program or hold things of yours, such as saved games.":
        "Las carpetas van a la Papelera y se hace una copia de seguridad de las claves del registro antes de borrarlas, así que puedes deshacerlo. Lo marcado como \\\"Revisar\\\" podría ser de otro programa o tener cosas tuyas, como partidas guardadas.",
    "Select safe ones": "Seleccionar los seguros",
    "Select all": "Seleccionar todo",
    "Skip": "Omitir",
    "Delete selected ({})": "Borrar seleccionados ({})",
    "Delete the selected leftovers?": "¿Borrar los restos seleccionados?",
    "Folders go to the Recycle Bin and registry keys are backed up first.":
        "Las carpetas van a la Papelera y las claves del registro se guardan antes en una copia.",
    "Uninstall 1 program?": "¿Desinstalar 1 programa?",
    "Uninstall {} programs?": "¿Desinstalar {} programas?",
    "The program will be removed from your computer. Afterwards GZ Clean will look for leftovers.":
        "El programa se quitará del ordenador. Después GZ Clean buscará los restos que deje.",
    "The programs will be removed one after another. Afterwards GZ Clean will look for leftovers.":
        "Los programas se quitarán uno detrás de otro. Después GZ Clean buscará los restos que dejen.",
    "Could not create a restore point": "No se pudo crear un punto de restauración",
    "Windows could not create a System Restore point ({}). It is usually because System Protection is turned off. Continue without it?":
        "Windows no pudo crear un punto de restauración ({}). Normalmente es porque la Protección del sistema está desactivada. ¿Continuar sin él?",
    "Continue": "Continuar",
    "Language": "Idioma",
    "Same as Windows": "Igual que Windows",
    "Theme": "Tema",
    "Light": "Claro",
    "Dark": "Oscuro",
    "Create a restore point before uninstalling": "Crear un punto de restauración antes de desinstalar",
    "If something goes wrong, Windows can go back to how it was. It can take up to a minute.":
        "Si algo sale mal, Windows puede volver a como estaba. Puede tardar hasta un minuto.",
    "Uninstall silently when possible": "Desinstalar en silencio cuando se pueda",
    "Programs that support it are removed without showing their uninstall wizard.":
        "Los programas que lo permiten se quitan sin mostrar su asistente de desinstalación.",
    "About": "Acerca de",
    "Free and open source software (MIT license).": "Software libre y de código abierto (licencia MIT).",
    "Running as administrator.": "Funcionando como administrador.",
    "Not running as administrator: fast scans and some uninstalls are not available.":
        "No funciona como administrador: el análisis rápido y algunas desinstalaciones no están disponibles.",
    "Icons by Lucide (ISC license). Gabarito font (OFL license).": "Iconos de Lucide (licencia ISC). Tipografía Gabarito (licencia OFL).",
    "Fast scan": "Análisis rápido",
    "See what is taking up space on your computer.": "Descubre qué ocupa espacio en tu ordenador.",
    "GZ Clean is not running as administrator. Scans will work, but more slowly.":
        "GZ Clean no funciona como administrador. Los análisis funcionarán, pero más despacio.",
    "Analyze a single folder": "Analizar una sola carpeta",
    "Choose folder…": "Elegir carpeta…",
    "Analyzing {}": "Analizando {}",
    "files": "archivos",
    "found": "encontrados",
    "Choose another drive": "Elegir otro disco",
    "Up one level": "Subir un nivel",
    "Contents": "Contenido",
    "This folder is empty": "Esta carpeta está vacía",
    "Open": "Abrir",
    "Delete": "Borrar",
    "Move to the Recycle Bin?": "¿Mover a la Papelera?",
    "\\\"{}\\\" ({}) will be moved to the Recycle Bin. You can restore it from there if you change your mind.":
        "\\\"{}\\\" ({}) se moverá a la Papelera. Puedes recuperarlo desde allí si cambias de idea.",
    "Programs that open by themselves when you turn on your computer. Turning them off makes Windows start faster. Nothing is uninstalled.":
        "Programas que se abren solos al encender el ordenador. Desactivarlos hace que Windows arranque más rápido. No se desinstala nada.",
    "Nothing starts with Windows": "Nada se abre al iniciar Windows",
    "No programs are set to open when you sign in.": "Ningún programa está configurado para abrirse al iniciar sesión.",
    # The vulture's voice (ui/bird.slint)
    "Which drive shall I sniff?": "¿Qué disco olfateo?",
    "Sniffing the drive…": "Olfateando el disco…",
    "Yum…": "Ñam…",
    "There's {} here. What shall I eat?": "Aquí hay {}. ¿Qué me como?",
    "Anything left over here?": "¿Sobra algo por aquí?",
    "Sniffing for leftovers…": "Olfateando restos…",
    "I smell {} of leftovers": "Huelo {} de restos",
    "What shall I clear away?": "¿Qué recojo?",
    "Not a crumb left here": "Aquí no queda ni una miga",
    "Sniffing out programs…": "Olfateando programas…",
    "No backup this time?": "¿Sin copia esta vez?",
    "First, a backup just in case": "Antes, una copia por si acaso",
    "Yum… ({} of {})": "Ñam… ({} de {})",
    "I'm done here": "Aquí ya he terminado",
    "Shall I eat this one?": "¿Me como este?",
    "Shall I eat these {}?": "¿Me como estos {}?",
    "Which program don't you use anymore?": "¿Qué programa ya no usas?",
    "Sniffing…": "Olfateando…",
    "Who gets up early with Windows?": "¿Quién madruga con Windows?",
    "Sniffing for repeats…": "Olfateando repetidos…",
    "I smell {} of repeats": "Huelo {} repetidos",
    "Nothing repeated here": "Aquí no hay nada repetido",
    "Shall we look for repeats?": "¿Buscamos repetidos?",
    "You're the boss here": "Aquí mandas tú",
    "Force removal of the one that failed": "Quitar a la fuerza el que ha fallado",
    "Force removal of the {} that failed": "Quitar a la fuerza los {} que han fallado",
    "Force removal?": "¿Quitar a la fuerza?",
    "For programs whose uninstaller failed: GZ Clean looks for their folders and registry keys, and for their entry in the list of installed programs, so you can delete them. Folders go to the Recycle Bin and keys are backed up first. Use it only for programs that are broken or will not go away.": "Para programas cuyo desinstalador ha fallado: GZ Clean busca sus carpetas y claves del registro, y su entrada en la lista de programas instalados, para que puedas borrarlas. Las carpetas van a la Papelera y las claves se guardan antes en una copia. Úsalo solo con programas rotos o que no hay manera de quitar.",
    "Look for remains": "Buscar sus restos",
    "Updates": "Actualizaciones",
    "Checking…": "Buscando…",
    "You have the latest version ({}).": "Tienes la última versión ({}).",
    "Downloading version {}… {}%": "Descargando la versión {}… {}%",
    "Version {} is ready: it installs as soon as nothing is running, and GZ Clean opens again by itself.": "La versión {} está lista: se instala en cuanto no haya nada en marcha y GZ Clean se vuelve a abrir solo.",
    "Could not look for the update or download it ({}).": "No se pudo buscar o descargar la actualización ({}).",
    "Could not install the new version ({}).": "No se pudo instalar la versión nueva ({}).",
    "GZ Clean looks for new versions when it opens and every 6 hours, and installs them by itself.": "GZ Clean busca versiones nuevas al abrirse y cada 6 horas, y las instala solo.",
    "Check for updates": "Buscar actualizaciones",
}

def main():
    strings = extract.ui_strings()
    missing = [s for s in strings if s not in ES]
    if missing:
        for m in missing:
            print("no translation for:", m)
        sys.exit(1)
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    out = ['msgid ""', 'msgstr ""', '"Content-Type: text/plain; charset=UTF-8\\n"', '"Language: es\\n"',
           '"Plural-Forms: nplurals=2; plural=(n != 1);\\n"', ""]
    for s in strings:
        out += [f'msgid "{s}"', f'msgstr "{ES[s]}"', ""]
    path = os.path.join(root, "lang", "es", "LC_MESSAGES", "gz-clean.po")
    open(path, "w", encoding="utf-8").write("\n".join(out))
    print(f"wrote {len(strings)} translations to {path}")

if __name__ == "__main__":
    main()
