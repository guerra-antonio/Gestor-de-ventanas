# La versión para macOS: qué cambió

Notas del 30/12/2026, para llevar los cambios al PC donde se compila la versión de Windows. La base es la 1.0.0 de Windows, la del paquete `Gestor-de-Ventanas-MAC.zip`.

**Conviene volver a compilar el `.exe`.** El de `instaladores/` es el original de ese paquete y funciona: los gestos son los mismos. Pero algunos archivos comunes cambiaron después, y así los dos instaladores saldrán del mismo código.

## Qué hacer en el PC

1. Lleva allí el proyecto: copia la carpeta entera o, si ya está en GitHub, descárgalo.
2. En PowerShell, desde la carpeta del proyecto, pasa las pruebas y compila:

   ```powershell
   cargo test --workspace
   cargo test -p gestor-platform --test ventanas_reales -- --ignored --test-threads=1
   cd src-tauri
   $env:RUSTFLAGS = "--remap-path-prefix=$env:USERPROFILE=C:\build"
   cargo tauri build
   ```

   La línea de `RUSTFLAGS` evita que el programa lleve dentro la ruta de tu carpeta, con tu nombre de usuario.
3. Instálalo encima del que tienes, que conserva los ajustes, y graba un atajo en Ajustes: es lo que más cambió.
4. Sustituye el `.exe` de `instaladores/` por el nuevo. Se llama igual.

## Archivos nuevos

| Archivo | Contenido |
|---|---|
| `crates/platform/src/macos/` | Lo propio de macOS: ventanas, atajos, permiso, avisos y arranque. |
| `crates/platform/tests/ventanas_reales_mac.rs` | 30 pruebas con ventanas y teclas de verdad. |
| `crates/platform/examples/ventana_prueba_mac.rs` | La ventana que usan esas pruebas. |
| `crates/platform/examples/diagnostico_mac.rs` | Mide una aplicación cualquiera: si queda en su sitio y cuánto tarda. |
| `src-tauri/src/tray_mac.rs` | Icono y menú de la barra de menús. |
| `src-tauri/tauri.macos.conf.json`, `src-tauri/Info.plist` | Lo que Tauri añade a la configuración general al empaquetar en un Mac. |
| `src-tauri/icons/icon.icns`, `src-tauri/icons/bandeja/mac*.png` | Iconos de macOS. Los crea `tools/arte`. |
| `instaladores/Gestor de Ventanas_1.0.0_universal.dmg` | El instalador. |

## Archivos comunes que cambiaron

`crates/core` y `crates/platform/src/windows` están intactos: la lógica de los gestos y lo propio de Windows no se tocaron.

| Archivo | Cambio | ¿Afecta a Windows? |
|---|---|---|
| `ui/app.js` | Al grabar un atajo que ya tiene otro programa, la tecla no llega a la ventana y no pasaba nada. Ahora se explica al soltar las teclas (caso 50). También esconde la opción de administrador y enseña el permiso en un Mac. | **Sí**, el aviso al grabar. |
| `src-tauri/src/main.rs` | El arranque de cada sistema va en su propia función y comparten el resto. Al cerrar Ajustes, los atajos se reanudan desde otro hilo, porque en un Mac podía bloquearse. | **Sí**, aunque hace lo mismo. |
| `src-tauri/src/app.rs` | Textos de cada sistema y permiso de macOS. Cada aviso dice qué abre al pulsarlo. | Hace lo mismo. |
| `src-tauri/src/window.rs` | Texto de error de cada sistema. En un Mac, la ventana no guarda datos de navegación. | No. |
| `ui/index.html`, `ui/estilo.css` | Tarjeta del permiso, solo en un Mac. | No. |
| `crates/platform/src/lib.rs`, `crates/platform/Cargo.toml` | Dan entrada al módulo `macos` y a sus bibliotecas. | No. |
| `Cargo.lock` | Las bibliotecas de macOS. Las que ya había siguen en la misma versión. | No. |
| `tools/arte/` | Dibuja también los iconos de macOS. Los de Windows y las animaciones salen idénticos, byte a byte. | No. |
| `README.md`, `docs/especificacion.md`, `docs/ajustes.png` | Los dos sistemas. La imagen es ahora la de un Mac. | No. |
| `.gitignore` | También los restos de cada sistema, como `.DS_Store`. | No. |

La versión de Windows se revisó desde el Mac con `cargo clippy --target x86_64-pc-windows-msvc`, sin errores ni avisos. **No se ha ejecutado**: eso solo se puede hacer en el PC.

## Decisiones

- **El octante.** Para saber si la mitad sigue a la vista se pregunta al sistema, no a su aplicación. Así, una que no responde no retrasa la flecha.
- **Lo que tapa la mitad.** Solo cuentan las ventanas de programas. Las capas transparentes con las que algunas utilidades cubren la pantalla no apagan el octante.
- **Pestañas.** En macOS, cada pestaña del Finder, de Terminal o de Safari es una ventana distinta. Si en la mitad se cambia de pestaña, sigue contando como ocupada.
- **Maximizar** llena el área útil. Nunca usa la pantalla completa de macOS, que lleva la ventana a otro escritorio. El segundo Enter la devuelve a su sitio.
- **Permiso.** macOS 27.3 cambió su nombre y su apartado, y ya no enseña un mensaje propio al pedirlo. La ventana explica los pasos según la versión y el botón abre el apartado correcto.
- **Orden de los cambios.** En macOS, el tamaño y la posición se cambian por separado, y el tamaño tarda más. La ventana se redimensiona primero y se mueve al final, para que no se despegue del borde por el camino.
- **Animación.** Los límites que ya tenía el motor sirvieron sin cambios.
- **Atajos.** Se piden en exclusiva, la única forma de saber si están ocupados. Los de programas que no los piden así, como Rectangle, no se detectan.
- **macOS 13** es la versión mínima, por la forma de abrirse con la sesión.
- **El menú de la barra no responde a VoiceOver**, por un límite de la biblioteca que lo dibuja. A Ajustes se llega abriendo el programa otra vez.
- **El certificado de firma** se llama «Gestos de ventanas», como la versión anterior. Solo se ve al inspeccionar la firma, y cambiarlo obligaría a dar otra vez el permiso.

## Qué se comprobó

En un Mac con procesador M3 y macOS 27.3, con un monitor de 3440 × 1440 a 170 Hz:

- Las 82 pruebas de `crates/core`, sin cambiarlas, y las 30 con ventanas y teclas de verdad. Entre ellas, los 36 sitios de la cuadrícula, exactos al punto.
- El octante mientras la mitad está a la vista y también minimizada, oculta, en otro escritorio, tapada, con otra pestaña delante y cerrada. Con una mitad que no responde, la flecha tarda lo mismo.
- El programa instalado, con teclas reales. Una ventana del Finder en la mitad, y una de Terminal y otra de TextEdit en sus cuartos: las tres quedan al punto. También las opciones de **Cuadrícula**, grabar un atajo, cerrarlo y volver a abrirlo, dar el permiso con él abierto, el interruptor de **Abrir al iniciar sesión** y el arranque con el mismo aviso que manda macOS al empezar la sesión.
- La animación: empieza entre 10 y 70 ms después de pulsar y termina antes de 180.
- El gasto: 14 MB de memoria, los mismos después de 80 pulsaciones, y nada de procesador en reposo.
- El `.dmg`: firma válida, programa para los dos procesadores y sin rutas personales.

En una copia de prueba, con sus propios ajustes:

- La primera apertura, la guía y Ajustes, en claro y en oscuro.
- El aviso de que otro programa ya tiene los atajos.
- Simulado, sin tocar la configuración del Mac: una pantalla de 16:10, en la que «Automática» usa mitades y esquinas; la de un portátil; «Reducir movimiento»; y perder y recuperar el permiso con el programa abierto.

## Qué queda sin comprobar

- Un Mac con Intel y las versiones de macOS anteriores a la 27.3.
- Dos monitores de distinta forma a la vez, con «Automática»: solo había uno conectado.
- Quitar el permiso de verdad con el programa abierto, y limitarlo a algunas aplicaciones.
- Un inicio de sesión de verdad.
- Los avisos de macOS, que antes preguntan al usuario si los quiere.
- Stage Manager y VoiceOver en marcha.
- La primera apertura después de descargarlo de internet. Los nombres de los botones se leyeron en el propio macOS.

## Cómo se hizo el `.dmg`

```sh
cd src-tauri
CI=true RUSTFLAGS="--remap-path-prefix=$HOME=/build" cargo tauri build --target universal-apple-darwin
```

Necesita en el llavero el certificado «Gestos de ventanas». Solo está en el Mac donde se creó: expórtalo desde Acceso a Llaveros y guarda la copia en un lugar privado, nunca en el proyecto. Si se pierde, habrá que firmar con otro y volver a dar el permiso.
