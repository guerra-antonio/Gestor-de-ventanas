# Gestor de Ventanas

Organiza las ventanas con cuatro flechas y Enter. Pensado para monitores ultrawide: tres programas lado a lado sin tocar el ratón. En los demás monitores, mitades y esquinas. Funciona igual en Windows 10 y 11 y en macOS 13 o posterior.

Cada flecha mueve la ventana al instante. Si pulsas otra antes de un segundo, continúa desde ahí.

![La ventana pasa del tercio derecho al central y al izquierdo](docs/demo-tercios.svg)

![Una ventana ocupa la mitad izquierda, y otras dos, un cuarto cada una](docs/demo-octante.svg)

![La ventana ocupa el tercio derecho, crece a la mitad y se queda en la esquina superior](docs/demo-esquina.svg)

## Atajos

| Acción | Windows | Mac |
|---|---|---|
| Izquierda, derecha, arriba, abajo | <kbd>Ctrl</kbd> <kbd>Alt</kbd> y la flecha | <kbd>Control ⌃</kbd> <kbd>Opción ⌥</kbd> y la flecha |
| Maximizar, y volver al tamaño anterior | <kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>Enter</kbd> | <kbd>Control ⌃</kbd> <kbd>Opción ⌥</kbd> <kbd>Enter ↩</kbd> |

Se pueden cambiar en Ajustes.

## Secuencias

Mantén esas dos teclas y ve pulsando flechas.

### En un monitor ultrawide

| Para dejar la ventana en… | Pulsa |
|---|---|
| Un tercio de los lados | `→` o `←` |
| El tercio central | `→ ←` o `← →` |
| La mitad derecha o izquierda | `→ →` o `← ←` |
| Dos tercios | `→ → →` o `← ← ←` |
| Media altura de un tercio | `→ ↑`, `→ ← ↓`, `← ↑`… |
| Una esquina, un cuarto de la pantalla | `↑ →`, `↓ ←`, `→ → ↑`… |
| La mitad superior o inferior | `↑` o `↓` |
| Toda la pantalla | `Enter`, y otra vez `Enter` para volver |

**Una mitad y dos cuartos.** Cuando una ventana ocupa la mitad, las demás empiezan por un cuarto del ancho en vez de por un tercio, para que encajen a su lado:

| Ventana | Pulsa | Queda en… |
|---|---|---|
| Primera | `← ←` | La mitad izquierda |
| Segunda | `→` | El cuarto derecho |
| Tercera | `→ ←` | El cuarto de al lado |

Vale mientras esa mitad siga en su sitio y a la vista. Al moverla, vuelven los tercios. Dos pulsaciones hacia un lado son siempre la mitad, y tres, dos tercios.

### En los demás monitores

| Para dejar la ventana en… | Pulsa |
|---|---|
| Una mitad | `←`, `→`, `↑` o `↓` |
| Una esquina | `← ↑`, `↑ ←`, `→ ↓`… |
| Toda la pantalla | `Enter`, y otra vez `Enter` para volver |

El programa distingue solo qué monitor es ultrawide: el que mide de ancho al menos el doble que de alto. En Ajustes, **Cuadrícula** permite usar en todos la forma de los ultrawide o la normal.

### Conviene saber

- **Al parar, la ventana se queda donde está.** Pasado un segundo, la siguiente flecha empieza de nuevo. Ese tiempo se ajusta de 0,1 a 3 segundos.
- **Todo ocurre en la pantalla donde está la ventana.** Ningún atajo la lleva a otro monitor.
- **Las columnas encajan al píxel**, sin huecos ni bordes montados, también cuando el ancho no es divisible entre tres.
- **Si una ventana no puede encogerse tanto**, se queda lo más cerca posible y la secuencia continúa.

## Instalar

Los instaladores están en el apartado **Releases** de esta página.

### En Windows

1. Descarga el archivo que termina en `x64-setup.exe` y ábrelo.
2. No está firmado. Si aparece «Windows protegió su PC», pulsa **Más información** y **Ejecutar de todas formas**.
3. Windows pedirá permiso para instalarlo en Archivos de programa.

El programa vive en la bandeja del sistema, junto al reloj. Un clic en su icono abre Ajustes, y el botón derecho, el menú. Windows 11 suele esconderlo tras la flecha `^`: arrástralo a la barra si lo quieres siempre a la vista.

### En un Mac

1. Descarga el archivo que termina en `universal.dmg`, ábrelo y arrastra **Gestor de Ventanas** a la carpeta Applications. Sirve para los Mac con procesador de Apple y con Intel.
2. Ábrelo desde Aplicaciones. No está certificado por Apple, así que la primera vez macOS avisará de que no lo ha abierto. Cierra ese aviso, entra en Ajustes del Sistema, **Privacidad y seguridad**, baja hasta el final y pulsa **Abrir igualmente** (en Latinoamérica, **Abrir de todos modos**). Solo hay que hacerlo una vez, aunque macOS puede volver a pedirlo con cada versión que descargues.
3. Dale [permiso para mover ventanas](#permiso-en-un-mac). El propio programa explica cómo.

El programa vive en la barra de menús, junto al reloj, sin icono en el Dock. Un clic en su icono abre el menú. También se llega a Ajustes abriendo el programa otra vez.

Para actualizarlo, sal del programa y sustituye la aplicación por la nueva. Conserva los ajustes y el permiso.

### En los dos

La primera vez aparece la guía, que se puede probar con su propia ventana. Para que el programa se abra con el equipo, activa **Abrir al iniciar sesión** en Ajustes.

<img src="docs/ajustes.png" alt="Ajustes en un Mac: tiempo entre pulsaciones, cuadrícula, atajos y opciones generales" width="520">

## Permisos y privacidad

El programa solo recibe sus cinco combinaciones. No lee lo que escribes ni el contenido de las ventanas, y no envía nada a ningún sitio. Los ajustes se guardan en `%APPDATA%\Gestor de Ventanas` en Windows y en `~/Library/Application Support/Gestor de Ventanas` en un Mac.

### Permiso en Windows

No necesita ninguno para mover las ventanas normales. Windows no deja que un programa corriente mueva las de otro abierto como administrador, por ejemplo el Administrador de tareas. Si los usas, activa **Mover también programas de administrador** en Ajustes. Windows pedirá permiso esa vez y no volverá a preguntar.

### Permiso en un Mac

macOS no deja mover las ventanas de otros programas sin tu permiso. Mientras falta, los atajos no mueven nada y el icono de la barra sale apagado. Se da en Ajustes del Sistema, **Privacidad y seguridad**, y el programa te lleva hasta ahí:

- **Desde macOS 27.3**, en **Anulación de las protecciones del sistema y las apps** (en Latinoamérica, **Anular protección del sistema y de las apps**). Pulsa **+**, elige Gestor de Ventanas entre las solicitudes recientes y después **Anular protecciones del sistema**. [Apple lo explica aquí](https://support.apple.com/es-lamr/149699).
- **En versiones anteriores**, en **Accesibilidad**. Activa Gestor de Ventanas en la lista.

Es un permiso muy amplio, porque macOS no tiene uno que sirva solo para mover ventanas. El programa lo usa para saber dónde están y cambiarlas de sitio, y nada más. Desde macOS 27.3 también puedes limitarlo a las aplicaciones que elijas: solo moverá las ventanas de esas.

## Desinstalar

**En Windows**, entra en Configuración, **Aplicaciones**, **Aplicaciones instaladas**, busca «Gestor de Ventanas» y elige **Desinstalar**. Marca la casilla de los datos si quieres borrar también los ajustes.

**En un Mac:**

1. En los ajustes del programa, desactiva **Abrir al iniciar sesión**. Después, elige **Salir** en el menú de su icono.
2. Lleva Gestor de Ventanas de la carpeta Aplicaciones a la Papelera.
3. En la lista del permiso, selecciónalo y pulsa **−**.
4. Si quieres borrar también los ajustes, elige en el Finder **Ir**, **Ir a la carpeta…** y elimina `~/Library/Application Support/Gestor de Ventanas`, `~/Library/WebKit/io.github.gestor-de-ventanas` y `~/Library/Preferences/io.github.gestor-de-ventanas.plist`.

## Si algo no funciona

- **Un atajo no hace nada.** Quizá lo usa otro programa, como el de la tarjeta gráfica. Ajustes lo señala y permite elegir otra combinación.
- **La ventana ocupa un cuarto y esperabas un tercio.** Hay otra ventana en la mitad de esa pantalla. Si no quieres que influya, llévala a otro sitio.
- **Una ventana concreta no se mueve.** Puede estar a pantalla completa, como un juego. En Windows, ser de un programa de administrador. En un Mac, de una aplicación que no está entre las que permitiste.
- **Una ventana salta en lugar de deslizarse.** Tarda en redibujarse, y se vería a tirones. Si lo prefieres para todas, desactiva **Animar los movimientos**.

Solo en un Mac:

- **Responden dos programas a la vez.** Rectangle y otros parecidos usan las mismas combinaciones, y macOS no siempre deja saberlo. Cierra uno de los dos o cambia los atajos.
- **Usas VoiceOver.** Control + Opción son también sus teclas. Elige otras combinaciones en Ajustes. El menú de la barra no responde a VoiceOver: para llegar a Ajustes, abre el programa otra vez.
- **El permiso está dado, pero no se mueve nada.** Quita el programa de la lista con **−** y vuelve a añadirlo. Ocurre al cambiar a una copia con otra firma, por ejemplo una compilada por ti.

## Compilar

Hace falta [Rust](https://rustup.rs) y, además:

- **En Windows**, las [Build Tools de Visual Studio](https://visualstudio.microsoft.com/es/visual-cpp-build-tools/) con «Desarrollo para el escritorio con C++».
- **En un Mac**, las herramientas de línea de comandos de Xcode: `xcode-select --install`.

En los dos se instala antes el empaquetador:

```sh
cargo install tauri-cli --version "^2" --locked
cd src-tauri
```

**En Windows.** El instalador queda en `target/release/bundle/nsis`.

```sh
cargo tauri build
```

**En un Mac.** El `.dmg` queda en `target/universal-apple-darwin/release/bundle/dmg`.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
CI=true APPLE_SIGNING_IDENTITY=- cargo tauri build --target universal-apple-darwin
```

`CI=true` evita que Tauri maneje el Finder, y `APPLE_SIGNING_IDENTITY=-` firma sin certificado. macOS toma entonces cada compilación por un programa distinto y hay que volver a dar el permiso. Para conservarlo, crea en Acceso a Llaveros un certificado de «Firma de código» y pon ahí su nombre, siempre el mismo.

| Carpeta | Contenido |
|---|---|
| `crates/core` | Qué significa cada pulsación, a qué rectángulo lleva y cómo se anima. No depende del sistema. |
| `crates/platform` | Lo propio de cada sistema: atajos globales, mover ventanas, arranque. |
| `src-tauri` | El programa: bandeja o barra de menús, ventana e instaladores. |
| `ui` | Ajustes y guía. |
| `tools/arte` | Dibuja los iconos y las animaciones de esta página. |
| `docs` | [Especificación](docs/especificacion.md) del comportamiento. |

```sh
cargo test --workspace
```

También hay pruebas con ventanas de verdad. Simulan el teclado, así que no toques nada mientras tanto. En un Mac, la aplicación desde la que las lanzas necesita el mismo permiso que el programa.

```sh
# En Windows:
cargo test -p gestor-platform --test ventanas_reales -- --ignored --test-threads=1
# En un Mac:
cargo test -p gestor-platform --test ventanas_reales_mac -- --ignored
```
