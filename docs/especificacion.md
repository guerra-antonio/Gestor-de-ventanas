# Gestor de Ventanas

**Especificación funcional · v1.0 · macOS y Windows**

> **Cambios respecto a la v0.2.** La aplicación se llama **Gestor de Ventanas**. Con una ventana en la mitad de la pantalla, las demás se colocan en cuartos de ancho: es el octante (3.8). En los monitores que no son ultrawide se usa solo la cuadrícula de 2 × 2, y se puede elegir en Ajustes (3.9). Las demás secuencias no cambian.

Desarrolla una utilidad de escritorio que permita organizar la ventana activa con cuatro flechas y Enter. El uso principal será trabajar en un monitor ultrawide con tres aplicaciones lado a lado. La misma secuencia debe producir la misma distribución en ambos sistemas. Solo cambian las teclas modificadoras.

La interacción debe sentirse inmediata. Al pulsar derecha se ve el tercio derecho en ese instante. Si la siguiente pulsación es izquierda y llega a tiempo, se ve el tercio central. Si después llega arriba, la ventana ocupa la mitad superior de ese tercio. Al dejar de pulsar teclas, la ventana se queda exactamente donde está.

Las secciones 1 a 4 describen el comportamiento acordado. La sección 5 reúne las decisiones que completan los casos abiertos. Las secciones restantes detallan la implementación recomendada y las pruebas.

## 1. Atajos globales

| Acción | macOS | Windows |
|---|---|---|
| Izquierda | Control + Opción + ← | Ctrl + Alt + ← |
| Derecha | Control + Opción + → | Ctrl + Alt + → |
| Arriba | Control + Opción + ↑ | Ctrl + Alt + ↑ |
| Abajo | Control + Opción + ↓ | Ctrl + Alt + ↓ |
| Maximizar | Control + Opción + Enter (Return) | Ctrl + Alt + Enter |

En todo el documento, cada flecha representa el atajo completo. Para ejecutar `→ ← ↑` en Mac, mantén presionadas Control y Opción, pulsa y suelta derecha, pulsa y suelta izquierda y, por último, pulsa arriba. En Windows se hace lo mismo manteniendo Ctrl y Alt. Las flechas se pulsan sucesivamente. Las flechas y Enter sin los modificadores conservan su función habitual.

Estas son las combinaciones iniciales. Cada una se puede cambiar en Ajustes, por ejemplo si choca con un atajo de otro programa. En los teclados de Windows con AltGr, esa tecla suele equivaler a Ctrl + Alt, de modo que `AltGr + →` también funciona.

Esta versión se concentra en mover, redimensionar y maximizar. Los atajos adicionales de Rectangle para centrar libremente o ir a esquinas con letras quedan fuera. Las esquinas se alcanzan con las flechas.

## 2. Cuándo termina una secuencia

En Ajustes, incluir un **control deslizante continuo** llamado **Tiempo entre pulsaciones**. Mostrar el valor mientras se arrastra. El valor inicial es **1,000 s** (1000 ms). Se debe poder elegir medio segundo o cualquier valor intermedio, por ejemplo **0,637 s**. Guardar la preferencia localmente, aplicarla sin reiniciar y recuperarla al volver a abrir el programa.

El ajuste puede incluir este texto de ayuda.

> Si vuelves a pulsar una flecha antes de que pase este tiempo, la ventana se mueve desde la posición que acabas de elegir. Si esperas más, empiezas de nuevo.

Sea `T` el tiempo seleccionado. Se mide la pausa entre dos pulsaciones válidas consecutivas. Cada flecha se ejecuta de inmediato y vuelve a iniciar la cuenta. Una secuencia puede durar más que `T` en total.

| Momento de la siguiente pulsación | Comportamiento |
|---|---|
| Antes de cumplir el plazo | Continuar desde el último resultado de esa ventana. |
| Al cumplir el plazo o después | Comenzar desde cero con la nueva tecla. |
| El plazo vence y nadie pulsa nada | Olvidar la secuencia y conservar el tamaño y la posición visibles. |

**Ejemplo con T = 500 ms.** Se pulsa `→` en el instante 0, `←` a los 400 ms y `↑` a los 800 ms. Ambas pausas duran 400 ms. El resultado es el tercio central superior, aunque hayan transcurrido 800 ms desde el comienzo.

**Ejemplo con una pausa.** Se pulsa `→` y, 600 ms después, `←`. Con T = 500 ms, la ventana va directamente del tercio derecho al izquierdo. Con T = 1000 ms, la misma combinación lleva al tercio central.

## 3. Movimiento y tamaño

La pantalla se divide de tres maneras, siempre en dos filas.

| Cuadrícula | Ancho de cada columna | Cuándo se usa |
|---|---|---|
| 2 × 2, los **cuadrantes** | 1/2 | En todos los monitores |
| 3 × 2, el **sextante** | 1/3 | En los ultrawide |
| 4 × 2, el **octante** | 1/4 | En los ultrawide, junto a una ventana que ocupa la mitad |

Los apartados 3.1 a 3.7 describen un monitor ultrawide en el que ninguna otra ventana ocupa la mitad. El 3.8 explica el octante, y el 3.9, los monitores que no son ultrawide.

**El orden de las flechas determina la cuadrícula activa.** La primera flecha horizontal inicia la cuadrícula de 3 × 2. Una sola flecha vertical al inicio activa la de 2 × 2. También se puede pasar de un tercio lateral de altura completa a la cuadrícula de 2 × 2 al repetir la flecha hacia ese mismo borde. Al vencer el plazo se olvida la cuadrícula y la ventana permanece donde está.

| Inicio de la secuencia | Cuadrícula activa | Resultado inmediato |
|---|---|---|
| `←` o `→` | 3 × 2 | Tercio izquierdo o derecho a altura completa |
| `↑` o `↓` | 2 × 2 | Mitad superior o inferior a todo el ancho |
| `← ←` o `→ →` | 2 × 2 desde el segundo toque | Mitad izquierda o derecha a altura completa |
| `← ← ←` o `→ → →` | 3 × 2 desde el tercer toque, ocupando dos columnas | Dos tercios izquierdos o derechos a altura completa |

La cuadrícula se elige con los propios atajos. En Ajustes solo se decide en qué monitores se usan las de 3 × 2 y 4 × 2.

### 3.1. Primera flecha horizontal

Una secuencia nueva empieza con independencia del tamaño y la posición que tenga la ventana en ese instante. Una flecha horizontal selecciona un tercio del ancho y toda la altura útil del monitor.

- `←` coloca la ventana en el tercio izquierdo.
- `→` coloca la ventana en el tercio derecho.

Por ejemplo, si la ventana ya está físicamente en el tercio derecho y la secuencia caducó, pulsar `→` vuelve a elegir el tercio derecho. Hace falta otra pulsación rápida para ampliarla.

### 3.2. Desplazamiento entre tercios

Dentro del plazo, una flecha que apunta hacia una columna vecina desplaza la ventana una sola columna en esa dirección. Conserva el ancho de un tercio.

| Secuencia rápida | Primera pulsación | Segunda pulsación | Tercera pulsación |
|---|---|---|---|
| `← → →` | Tercio izquierdo | Tercio central | Tercio derecho |
| `→ ← ←` | Tercio derecho | Tercio central | Tercio izquierdo |
| `→ ← →` | Tercio derecho | Tercio central | Tercio derecho |
| `← → ←` | Tercio izquierdo | Tercio central | Tercio izquierdo |

### 3.3. Entrada horizontal a la cuadrícula de 2 × 2

Cuando la ventana ocupa un tercio lateral de altura completa dentro de la secuencia y se vuelve a pulsar hacia ese mismo borde, el ancho pasa de un tercio a la mitad. El borde exterior queda fijo.

- `→ →` selecciona la mitad derecha.
- `← ←` selecciona la mitad izquierda.

**Una vez elegida una mitad, la flecha contraria lleva directamente a la otra mitad.** Se conserva el 50 % del ancho y la altura completa. Mientras las pulsaciones sigan dentro del plazo, se puede volver al lado anterior con un solo toque. El movimiento entre mitades nunca pasa por el tercio central.

| Secuencia rápida | Primera pulsación | Segunda pulsación | Tercera pulsación |
|---|---|---|---|
| `← ← →` | Tercio izquierdo | Mitad izquierda | Mitad derecha |
| `→ → ←` | Tercio derecho | Mitad derecha | Mitad izquierda |

Por ejemplo, después de `← ← →`, otra `←` rápida devuelve la ventana a la mitad izquierda. Si se deja vencer el plazo antes de esa última `←`, la ventana pasa al tercio izquierdo con altura completa. Si en cambio se pulsa `↑` a tiempo desde la mitad derecha, la ventana queda en el cuadrante superior derecho.

**La regla depende de la columna actual.** En `→ ← ←`, antes de la última pulsación la ventana está en el centro. La flecha izquierda todavía tiene una columna a la que avanzar. Por eso llega al tercio izquierdo. En `← ←`, la primera pulsación ya la había situado en el borde izquierdo y la segunda la amplía. Comparar solamente las dos últimas teclas provocaría un error.

### 3.4. Dos tercios

Cuando la ventana ocupa una mitad de altura completa dentro de la secuencia y se vuelve a pulsar hacia ese mismo borde, el ancho pasa de la mitad a dos tercios. El borde exterior queda fijo. La ventana ocupa entonces dos columnas contiguas de la cuadrícula de 3 × 2.

- `→ → →` selecciona los dos tercios derechos.
- `← ← ←` selecciona los dos tercios izquierdos.

Con `→ → →` en una ventana y `←` en otra, la pantalla queda repartida en 2/3 y 1/3 sin huecos.

La flecha contraria desplaza la ventana una columna, hasta los otros dos tercios, y conserva el ancho. Una flecha vertical conserva el ancho y elige la fila, con lo que la ventana ocupa un tercio de la superficie. Otra pulsación hacia el mismo borde conserva los dos tercios y renueva el plazo.

| Secuencia rápida | Primera pulsación | Segunda pulsación | Tercera pulsación | Cuarta pulsación |
|---|---|---|---|---|
| `→ → → ←` | Tercio derecho | Mitad derecha | Dos tercios derechos | Dos tercios izquierdos |
| `← ← ← ↑` | Tercio izquierdo | Mitad izquierda | Dos tercios izquierdos | Mitad superior de los dos tercios izquierdos |
| `← ← → →` | Tercio izquierdo | Mitad izquierda | Mitad derecha | Dos tercios derechos |

El último caso muestra que la regla depende de la posición actual y no de cuántas veces seguidas se haya pulsado la tecla.

### 3.5. Mitades superior e inferior

**Si ↑ o ↓ inicia una secuencia**, la cuadrícula de 2 × 2 se activa inmediatamente. Basta una pulsación. La ventana abarca las dos columnas de la fila superior con `↑` o inferior con `↓`. Ocupa el 100 % del ancho y el 50 % de la altura útil. Una flecha horizontal rápida elige una de esas dos columnas y conserva la fila, con lo que la ventana ocupa un cuarto.

**Si una flecha horizontal inició la secuencia y la ventana sigue en tercios**, la flecha vertical conserva la cuadrícula de 3 × 2. La activación directa de la cuadrícula de 2 × 2 mediante una flecha vertical solo se aplica al comenzar una secuencia.

**Si ya se eligió una columna y el plazo sigue vigente**, una flecha vertical conserva la columna y el ancho elegidos. `↑` elige la mitad superior del área útil y `↓` la inferior. La altura se calcula respecto del monitor, de modo que un tercio de ancho por media altura ocupa un sexto de la superficie. Media pantalla de ancho por media altura ocupa un cuarto.

| Distribución horizontal | Altura completa | Mitad superior | Mitad inferior |
|---|---|---|---|
| Tercio izquierdo | `←` | `← ↑` | `← ↓` |
| Tercio central, desde la izquierda | `← →` | `← → ↑` | `← → ↓` |
| Tercio central, desde la derecha | `→ ←` | `→ ← ↑` | `→ ← ↓` |
| Tercio derecho | `→` | `→ ↑` | `→ ↓` |
| Mitad izquierda | `← ←` | `← ← ↑` | `← ← ↓` |
| Mitad derecha | `→ →` | `→ → ↑` | `→ → ↓` |
| Dos tercios izquierdos | `← ← ←` | `← ← ← ↑` | `← ← ← ↓` |
| Dos tercios derechos | `→ → →` | `→ → → ↑` | `→ → → ↓` |

Estos dos recorridos ilustran la diferencia de tamaño.

- `→ ← ↑` pasa del tercio derecho al central y termina en la parte superior del centro. Ocupa **1/6**, aproximadamente el **16,67 %**.
- `→ → ↑` pasa del tercio derecho a la mitad derecha y termina en la esquina superior derecha. Ocupa **1/4**, exactamente el **25 %** en la geometría ideal.

### 3.6. Cómo influye el orden de los atajos

| Secuencia rápida | Cuadrícula al terminar | Posición | Área |
|---|---|---|---|
| `→ ↑` | 3 × 2 | Superior derecha | 1/6 |
| `↑ →` | 2 × 2 | Superior derecha | 1/4 |
| `← ↓` | 3 × 2 | Inferior izquierda | 1/6 |
| `↓ ←` | 2 × 2 | Inferior izquierda | 1/4 |
| `← ← → ↑` | 2 × 2 | Superior derecha | 1/4 |

En `← ← → ↑`, la segunda pulsación activa la cuadrícula de 2 × 2 y selecciona la mitad izquierda. La tercera lleva la ventana a la mitad derecha y la cuarta al cuadrante superior derecho. Si el plazo vence justo después de `← ←`, la secuencia nueva `→ ↑` termina en el sexto superior derecho.

### 3.7. Desplazarse dentro de cada cuadrícula

Una vez elegida una celda, cada flecha mueve la ventana a la celda vecina del eje correspondiente, siempre que exista. Se mantienen la cuadrícula y la proporción de la ventana, salvo el redondeo de los bordes. Se puede continuar sin límite de pulsaciones mientras cada pausa sea menor que el tiempo configurado. El comportamiento propuesto para las flechas que apuntan fuera de la cuadrícula figura en la sección 5.

| Paso | Tecla en la cuadrícula de 3 × 2 | Resultado | Tecla en la cuadrícula de 2 × 2 | Resultado |
|---|---|---|---|---|
| 1 | `←` | Tercio izquierdo | `↑` | Mitad superior |
| 2 | `↑` | Superior izquierda, 1/6 | `←` | Superior izquierda, 1/4 |
| 3 | `↓` | Inferior izquierda, 1/6 | `↓` | Inferior izquierda, 1/4 |
| 4 | `→` | Centro inferior, 1/6 | `→` | Inferior derecha, 1/4 |

En la cuadrícula de 3 × 2, `← ↑ ↓ → → ↑ ← ←` recorre las seis celdas y vuelve a la superior izquierda. En la de 2 × 2, `↑ ← ↓ → ↑ ←` recorre las cuatro y vuelve al cuadrante superior izquierdo. Cada resultado intermedio debe verse al pulsar la tecla.

### 3.8. Una mitad y dos cuartos: el octante

Junto a una ventana que ocupa la mitad no caben tercios, pero sí dos cuartos. Por eso esa ventana activa el **octante** para las demás. La primera flecha horizontal de cualquier otra ventana le da entonces **un cuarto del ancho** a altura completa, en lugar de un tercio.

| Ventana | Secuencia rápida | Resultado |
|---|---|---|
| Primera | `← ←` | Tercio izquierdo y mitad izquierda, como siempre. La mitad activa el octante para las demás. |
| Segunda | `→` | Cuarto derecho |
| Tercera | `→ ←` | Cuarto derecho y cuarto central derecho |

Las tres llenan la pantalla: 1/2, 1/4 y 1/4. Con la mitad derecha ocurre lo mismo en espejo, con `→ →`, `←` y `← →`.

Dentro del octante las flechas siguen las mismas reglas que en los tercios.

- Una flecha que apunta hacia una columna vecina desplaza la ventana una sola columna. `→ ← ← ←` recorre las cuatro.
- Hacia el borde en el que ya está, a altura completa, la ventana crece: un cuarto, la mitad y dos tercios. Así, **la mitad siempre son dos pulsaciones y los dos tercios, tres**, con octante o sin él.
- Una flecha vertical conserva la columna y elige la fila. `→ ↑` ocupa un octavo de la superficie.
- Empezar con `↑` o `↓` activa la cuadrícula de 2 × 2, como siempre.

**Cuándo está activo.** Se decide al comenzar cada secuencia y vale hasta que termina. Hace falta que en ese monitor haya *otra* ventana que cumpla todo esto:

1. Las flechas la dejaron en una columna de media pantalla de ancho, a altura completa o en un cuadrante.
2. Sigue en ese sitio. Se admiten los pocos píxeles que se ajusta una terminal.
3. Está a la vista: las ventanas que tiene encima dejan ver al menos una décima parte. La que se va a mover no cuenta como si la tapara.

No caduca con el tiempo entre pulsaciones. Termina cuando la mitad se mueve, cambia de tamaño, se maximiza, se minimiza, se cierra o queda tapada, y vuelve si ella vuelve. Una mitad que no se ve no debe decidir nada, porque parecería un error del programa.

**La ventana que ocupa la mitad no activa el octante para sí misma.** Sus secuencias nuevas empiezan por un tercio. Esa es la manera de volver a los tercios: basta con cambiarla de sitio.

### 3.9. Monitores que no son ultrawide

En una pantalla corriente, un tercio del ancho suele quedarse pequeño. Ahí solo se usa la cuadrícula de 2 × 2.

| Secuencia rápida | Resultado |
|---|---|
| `←` o `→` | Mitad izquierda o derecha a altura completa |
| `← ←`, `← ← ←`… | La misma mitad. El ancho no crece. |
| `← →` | Mitad izquierda y mitad derecha |
| `← ↑` o `↑ ←` | Cuadrante superior izquierdo, 1/4. Aquí el orden no importa. |
| `↑` o `↓` | Mitad superior o inferior a todo el ancho |

Un monitor es **ultrawide** si mide de ancho al menos el doble que de alto, contando la pantalla entera. Lo son los de 21:9 y 32:9. No lo son los de 16:9 y 16:10, ni ninguno en vertical. En Ajustes se puede decidir a mano.

| Opción de **Cuadrícula** | Monitores ultrawide | Los demás |
|---|---|---|
| **Automática**, la inicial | Sextante y octante | Solo 2 × 2 |
| **Ultrawide** | Sextante y octante | Sextante y octante |
| **Normal** | Solo 2 × 2 | Solo 2 × 2 |

## 4. Maximizar

El atajo con **Enter** se ejecuta de inmediato desde cualquier posición, incluso a mitad de una secuencia. La ventana ocupa toda el área útil del monitor actual y la secuencia termina. El siguiente atajo comienza desde cero.

Maximizar mantiene la ventana en el escritorio actual y respeta el espacio reservado por el sistema. En macOS se debe evitar la transición a un escritorio de pantalla completa. Por ejemplo, `→ → ↑`, seguido del atajo con Enter, maximiza. Una pulsación inmediata de `←` inicia una nueva secuencia en el tercio izquierdo a altura completa.

**Si la ventana ya está maximizada, el mismo atajo la devuelve al tamaño y la posición que tenía antes.** No hay límite de tiempo entre las dos pulsaciones. La secuencia también termina, y el siguiente atajo comienza desde cero. Por ejemplo, `→ → ↑ Enter Enter` devuelve la ventana al cuadrante superior derecho. En Windows funciona también con las ventanas maximizadas por otros medios, porque el sistema recuerda su tamaño anterior.

## 5. Decisiones para los casos abiertos

Las siguientes convenciones completan los casos que las secciones anteriores dejan abiertos. Son revisables.

| Situación | Comportamiento |
|---|---|
| Ajuste del tiempo | Deslizador sin posiciones prefijadas, de 0,100 a 3,000 s, y campo numérico editable con precisión de 1 ms. Permitir restablecer 1,000 s. Un cambio de ajuste cierra la secuencia pendiente. |
| Pulsación justo en el límite | Continuar solo si la pausa es estrictamente menor que T. Con T = 500 ms, 499 ms continúa y 500 ms reinicia. |
| Cuarta pulsación hacia el mismo borde | Conservar los dos tercios ya elegidos y renovar el plazo. No introducir otro tamaño ni cambiar de monitor. La siguiente flecha vertical sigue funcionando. |
| Flecha que apunta fuera de una celda con fila elegida | Conservar la celda y renovar el plazo. Por ejemplo, `← ↑ ←` mantiene el sexto superior izquierdo y `↑ ← ←` conserva el cuadrante superior izquierdo. El ancho solo crece a altura completa. |
| Repetir una flecha vertical en la misma dirección | Conservar la fila actual y renovar el plazo. Así, `↑ ← ↓ ↓ →` termina en el cuadrante inferior derecho. |
| Mantener una flecha presionada | Contar un único toque físico. Ignorar la repetición automática del sistema, incluso para el cálculo del tiempo. |
| Soltar y volver a pulsar los modificadores | Permitir continuar si se pulsa el siguiente atajo completo a tiempo. Soltar o presionar modificadores por sí solos no renueva el plazo. |
| Cambiar de ventana, incluso dentro de una misma aplicación | Cerrar la secuencia anterior. La nueva ventana empieza desde cero. Volver a la anterior tampoco recupera la secuencia. |
| Mover o redimensionar manualmente, cambiar de monitor o modificar el área útil | Descartar el estado previo. Distinguir los cambios manuales de los que genera el propio gestor. |
| Ventana que no alcanza el tamaño exacto, por tener un tamaño mínimo, un tamaño fijo o ajustarse por filas y columnas como algunas terminales | Respetar sus restricciones. Colocarla lo más cerca posible del destino, apoyada en el borde exterior de su zona y dentro del área útil. **Conservar la posición lógica**, de modo que la siguiente flecha continúe como si hubiera alcanzado el destino. No insistir. |
| Ventana sin permiso, a pantalla completa o que no se puede gestionar | No moverla y descartar la secuencia. Si el motivo es la falta de permisos, avisar una sola vez. Nunca actuar sobre otra ventana. |
| Animación | La ventana se desliza hasta su destino en poco más de una décima de segundo. Empieza a moverse con la pulsación y **la siguiente flecha no espera a que llegue**: parte del último destino pedido, nunca de un punto del recorrido. Las ventanas que tardan en redibujarse cambian directamente. Maximizar y restaurar usan la animación del propio sistema. Se puede desactivar en Ajustes, y no se usa si el sistema tiene desactivadas las animaciones. |
| Varios monitores | Todos los movimientos ocurren en el monitor donde está la ventana. Ningún atajo la lleva a otro. Si está entre dos, cuenta el que contiene la mayor parte. |
| Varias ventanas en la mitad | Cada una activa el octante de las demás. |
| Mitad que va de camino, o cuya aplicación está ocupada | Activa el octante desde que se pide. Si al final no llega, deja de contar. |
| Varios monitores con octante | Cada monitor tiene el suyo. Una mitad no influye en las ventanas de otro. |
| Reiniciar el programa | El octante no se recuerda. Vuelve al llevar otra vez una ventana a la mitad con las flechas. |
| Cambiar la cuadrícula en Ajustes | Se aplica sin reiniciar y cierra la secuencia pendiente. Las ventanas se quedan donde están. |
| Edición de atajos | Cada una de las cinco acciones admite una combinación propia con al menos un modificador (Ctrl, Alt o Windows; en Mac, Control, Opción o Comando). Mayúsculas por sí sola no basta. No se admiten combinaciones repetidas. El cambio se aplica sin reiniciar y cierra la secuencia pendiente. Si otro programa ya usa la combinación, avisar y conservar la anterior. Ofrecer restablecer las iniciales. |

## 6. Referencia para la implementación

### Estado de la ventana

Mantener una única secuencia activa en memoria. Guardar el identificador de ventana, el monitor y su área útil, la cuadrícula con la que empezó, la posición horizontal, la fila y el instante de la última pulsación válida. De las demás ventanas, recordar solo las que ocupan media pantalla de ancho y dónde quedaron, para saber si el octante está activo. Tras reiniciar el programa solo deben recuperarse los ajustes.

Una secuencia nueva parte sin cuadrícula seleccionada, independientemente del tamaño visible. En la tabla, la fila se conserva al mover horizontalmente y la columna se conserva al mover verticalmente. Las transiciones que apuntan fuera de la cuadrícula siguen las propuestas de la sección 5.

| Estado previo | Al pulsar ← | Al pulsar → |
|---|---|---|
| Sin cuadrícula, en un ultrawide | Tercio izquierdo, 3 × 2 | Tercio derecho, 3 × 2 |
| Sin cuadrícula, con el octante activo | Cuarto izquierdo, 4 × 2 | Cuarto derecho, 4 × 2 |
| Sin cuadrícula, en los demás monitores | Mitad izquierda, 2 × 2 | Mitad derecha, 2 × 2 |
| 4 × 2, cuarto izquierdo a altura completa | Mitad izquierda, activar 2 × 2 | Cuarto central izquierdo |
| 4 × 2, celda izquierda | Misma celda | Celda central izquierda |
| 4 × 2, columna central izquierda | Columna izquierda | Columna central derecha |
| 4 × 2, columna central derecha | Columna central izquierda | Columna derecha |
| 4 × 2, cuarto derecho a altura completa | Cuarto central derecho | Mitad derecha, activar 2 × 2 |
| 4 × 2, celda derecha | Celda central derecha | Misma celda |
| 3 × 2, tercio izquierdo a altura completa | Mitad izquierda, activar 2 × 2 | Tercio central |
| 3 × 2, celda izquierda | Misma celda | Celda central |
| 3 × 2, columna central | Columna izquierda | Columna derecha |
| 3 × 2, tercio derecho a altura completa | Tercio central | Mitad derecha, activar 2 × 2 |
| 3 × 2, celda derecha | Celda central | Misma celda |
| 2 × 2, mitad izquierda a altura completa | Dos tercios izquierdos, activar 3 × 2 | Mitad derecha |
| 2 × 2, mitad derecha a altura completa | Mitad izquierda | Dos tercios derechos, activar 3 × 2 |
| 2 × 2, con fila elegida | Columna izquierda | Columna derecha |
| 3 × 2, dos tercios izquierdos | Misma posición | Dos tercios derechos |
| 3 × 2, dos tercios derechos | Dos tercios izquierdos | Misma posición |

En un monitor que solo usa la cuadrícula de 2 × 2, las mitades no crecen. La flecha hacia el borde en el que ya está la ventana la deja donde estaba.

Para `↑` o `↓`, si aún no hay cuadrícula se activa 2 × 2 con ambas columnas seleccionadas. Si ya existe una cuadrícula, se conserva junto con el ancho actual. Después se elige la fila superior o inferior. Enter y el vencimiento del plazo descartan la cuadrícula activa. Solo Enter maximiza.

### Orden de procesamiento

1. Aceptar solo los cinco atajos registrados. Identificar la pulsación física y tomar su instante con un reloj monotónico. Descartar la repetición automática.
2. Identificar la ventana activa y su monitor. Si la ventana no se puede gestionar, limpiar la secuencia y terminar.
3. Si el atajo es Enter, limpiar la secuencia, maximizar (o restaurar, si la ventana ya estaba maximizada) y terminar.
4. Si se perdió el contexto o si la pausa es mayor o igual que T, iniciar un estado nuevo y elegir su cuadrícula: la de 2 × 2 si el monitor solo usa esa, la de 4 × 2 si el octante está activo (3.8) y la de 3 × 2 en otro caso. Evaluar la tecla actual también en este caso. Nunca consumir una pulsación solo para reiniciar.
5. Actualizar el eje correspondiente, calcular el rectángulo de destino y solicitar el cambio inmediatamente. Registrar el instante de la pulsación, incluso si el destino ya coincide con el actual.
6. Procesar las entradas en orden. Si llega otra pulsación mientras el sistema ajusta la ventana, tomar como referencia el último destino solicitado. Evitar que una respuesta tardía sobrescriba un destino posterior. Si el sistema rechaza el último ajuste, invalidar el estado. Que la ventana acabe con otro tamaño por sus propias restricciones no es un rechazo (sección 5).

La comparación temporal debe usar los instantes de entrada. La duración de una animación o de una llamada al sistema operativo no debe modificar la interpretación del gesto.

### Geometría

Trabajar sobre el rectángulo útil del monitor que contiene la mayor parte de la ventana, con origen superior izquierdo `(X, Y)`, ancho `W` y alto `H`. En caso de empate, preferir el monitor que contiene el centro de la ventana. Respetar las áreas reservadas para barra de menús, Dock o barra de tareas. Trabajar en una misma unidad de coordenadas y convertirla a la del sistema al aplicar el rectángulo.

Calcular los bordes compartidos una sola vez. Para valores positivos, redondear al entero más cercano y resolver los empates hacia arriba.

| Borde | Coordenada |
|---|---|
| Inicio y fin del ancho | `X` y `X + W` |
| Límites internos de los tercios | `X + redondear(W/3)` y `X + redondear(2W/3)` |
| División en mitades izquierda y derecha | `X + redondear(W/2)` |
| Límites internos de los cuartos | `X + redondear(W/4)`, `X + redondear(W/2)` y `X + redondear(3W/4)` |
| Inicio y fin de la altura | `Y` y `Y + H` |
| División superior e inferior | `Y + redondear(H/2)` |

Los dos tercios izquierdos van del inicio del ancho al segundo límite interno. Los dos tercios derechos van del primer límite interno al fin del ancho. Así comparten borde con el tercio que queda libre.

El ancho de cada zona resulta de restar sus bordes derecho e izquierdo. La altura resulta de restar los bordes inferior y superior. Así, los tercios cubren el ancho completo sin huecos ni solapamientos, incluso cuando el ancho es indivisible por tres. Lo mismo ocurre con los cuartos, solos o junto a una mitad.

**Ejemplo de referencia.** Para un área útil hipotética de 3440 × 1440 con origen (0, 0), las divisiones horizontales de los tercios quedan en 1147 y 2293. El ancho central es 1146. Las de los cuartos quedan en 860, 1720 y 2580. Las dimensiones reales pueden variar al descontar las barras del sistema.

| Secuencia | X | Y | Ancho | Alto |
|---|---:|---:|---:|---:|
| `↑` | 0 | 0 | 3440 | 720 |
| `←` | 0 | 0 | 1147 | 1440 |
| `→ ← ↑` | 1147 | 0 | 1146 | 720 |
| `← ↑ ↓ →` | 1147 | 720 | 1146 | 720 |
| `↑ ← ↓ →` | 1720 | 720 | 1720 | 720 |
| `→ ↑` | 2293 | 0 | 1147 | 720 |
| `↑ →` | 1720 | 0 | 1720 | 720 |
| `↓` | 0 | 720 | 3440 | 720 |
| `→ ↓` | 2293 | 720 | 1147 | 720 |
| `→ → ↑` | 1720 | 0 | 1720 | 720 |
| `← ← ↓` | 0 | 720 | 1720 | 720 |
| `← ← ←` | 0 | 0 | 2293 | 1440 |
| `→ → →` | 1147 | 0 | 2293 | 1440 |
| `→ → → ↑` | 1147 | 0 | 2293 | 720 |
| `→`, con el octante activo | 2580 | 0 | 860 | 1440 |
| `→ ←`, con el octante activo | 1720 | 0 | 860 | 1440 |
| `→ ← ↓`, con el octante activo | 1720 | 720 | 860 | 720 |
| `Enter` | 0 | 0 | 3440 | 1440 |

### Particularidades de cada sistema

- **Windows, bordes invisibles.** El rectángulo que maneja el sistema incluye un margen transparente alrededor de la ventana. Las zonas se calculan sobre la ventana visible y ese margen se compensa. De lo contrario quedan huecos entre los tercios.
- **Windows, ventanas maximizadas o acopladas.** Se devuelven a su estado normal directamente en el destino, sin mostrar un tamaño intermedio. Maximizar usa el estado nativo del sistema.
- **Windows, programas de administrador.** Un proceso normal no puede mover sus ventanas. Ajustes ofrece ejecutar la aplicación con ese mismo nivel.
- **macOS, permiso.** El de Accesibilidad lo concede el usuario y vale para todas las aplicaciones. Desde macOS 27.3 se llama «Anulación de las protecciones del sistema y las apps» y se puede limitar a algunas. Conviene firmar siempre con el mismo certificado para no perderlo en cada compilación.
- **macOS, Dock.** Con el Dock abajo y a la vista, el área útil termina un punto antes de tocarlo, porque el sistema no deja crecer más una ventana.
- **macOS, pestañas.** Para el sistema, cada pestaña de una ventana es una ventana distinta. Si en la que ocupa la mitad se cambia de pestaña, la mitad sigue ocupada y el octante continúa.

## 7. Apariencia, instalación y distribución

La aplicación debe tener una identidad visual propia y cuidada. El instalador, el icono de la aplicación y el icono de ejecución deben reconocerse como partes del mismo producto. Se propone una ventana panorámica dividida en tres columnas, con una de ellas destacada. Preparar una variante simplificada y legible en tamaños pequeños para fondos claros y oscuros.

- **macOS.** Aplicación instalable en formato `.app`, con acceso desde la barra de menús. Si falta autorización para controlar ventanas, explicar qué acción requiere el permiso y ofrecer una vía para abrir los ajustes correspondientes y verificar de nuevo.
- **Windows.** Instalador `.exe` con icono propio, acceso desde la bandeja del sistema y opción de desinstalación. Se instala en Archivos de programa, para que la ejecución como administrador sea segura.
- **Interfaz mínima propuesta.** Menú con Ajustes, guía de atajos y Salir. En Ajustes, dar prioridad al control de tiempo. Después, la cuadrícula, los atajos, la animación, abrir con la sesión (desactivado de entrada) y mover programas de administrador. La guía se puede probar con su propia ventana y solo explica lo que vale para el monitor en el que está. Mantener el foco en la aplicación que el usuario está organizando al ejecutar un atajo.
- **Privacidad y conflictos.** Registrar solo las combinaciones necesarias. No guardar el contenido de otras ventanas ni las teclas escritas. Si otro programa ocupa una combinación, identificar el atajo afectado y avisar al usuario.
- **Publicación gratuita en GitHub, prevista.** Preparar un README con instrucciones de instalación y desinstalación, permisos, mapa de atajos y ejemplos breves de las secuencias. Incluye tres demostraciones animadas: el recorrido entre tercios, la ampliación hasta un cuadrante, y una mitad con dos cuartos. El momento de publicar queda a decisión del autor.

## 8. Pruebas de aceptación

Usar una ventana redimensionable sin restricciones de tamaño, en un monitor ultrawide y sin otra ventana en la mitad, salvo que se indique otra cosa. Ejecutar los casos en ambos sistemas con sus modificadores correspondientes. En los casos sin tiempos explícitos, usar pausas de 200 ms y T = 1000 ms. Cada caso comienza sin una secuencia previa.

| ID | Entrada o acción | Resultado esperado |
|---|---|---|
| 01 | `→ ← ←` | Tercio derecho, central e izquierdo, en ese orden. |
| 02 | `← → →` | Tercio izquierdo, central y derecho, en ese orden. |
| 03 | `→ →` y, en una prueba independiente, `← ←` | Mitad derecha y mitad izquierda, respectivamente. |
| 04 | `→ ↑` | Tercio derecho superior, 1/6 del área. |
| 05 | `→ ← ↑` | Tercio central superior, 1/6 del área. |
| 06 | `← → ↓` | Tercio central inferior, 1/6 del área. |
| 07 | `→ → ↑` | Cuadrante superior derecho, 25 % del área. |
| 08 | `← ← ↓` | Cuadrante inferior izquierdo, 25 % del área. |
| 09 | `→`, esperar 1100 ms, `←` | Tercio izquierdo a altura completa. |
| 10 | `→`, esperar 1100 ms, `→` | Permanece en el tercio derecho a altura completa. |
| 11 | `→ ← ↑`, esperar 1500 ms sin pulsar | El tercio central superior permanece en pantalla. |
| 12 | `→ → ↑ Enter ←` | Primero cuadrante superior derecho, luego maximizada y finalmente tercio izquierdo a altura completa. |
| 13 | Con T = 500 ms, `→` a 0 ms, `←` a 400 ms, `↑` a 800 ms | Tercio central superior. |
| 14 | Con T = 500 ms, probar `→ ←` con pausas independientes de 499, 500 y 501 ms | Tercio central, tercio izquierdo y tercio izquierdo, respectivamente. |
| 15 | Elegir 637 ms, cerrar y abrir el programa | Sigue configurado en 637 ms. Una pausa de 636 ms encadena y una de 637 ms reinicia. |
| 16 | Mantener `→` presionada durante 2 s | Se registra una sola pulsación. Queda en el tercio derecho. |
| 17 | `→` sobre A, activar B y pulsar `←` antes de T | A conserva el tercio derecho y B va al tercio izquierdo. |
| 18 | `→ → → ↑` | La tercera flecha amplía a los dos tercios derechos. La cuarta elige su mitad superior, 1/3 del área. |
| 19 | `→ ↑ ↓ ←` | Tercio central inferior. La vertical cambia la fila y la horizontal la conserva. |
| 20 | `→ → ← ↓` | Mitad derecha tras el segundo toque, mitad izquierda tras el tercero y cuadrante inferior izquierdo tras el cuarto. |
| 21 | Pulsar flechas y Enter sin modificadores dentro de un editor | El editor recibe sus teclas normalmente. |
| 22 | Colocar tres ventanas en los tres tercios de un área útil de 3440 unidades de ancho | Los anchos suman 3440 y cada borde interior coincide con el de la ventana vecina. |
| 23 | Iniciar con `↑` desde una ventana de tamaño libre | Mitad superior completa, con el 100 % del ancho y el 50 % de la altura útil. |
| 24 | Pulsar `→`, esperar 1100 ms con T = 1000 ms y pulsar `↑` | La ventana pasa del tercio derecho a toda la mitad superior. Comparar con el caso 04, donde la pausa es de 200 ms y se conserva el ancho del tercio. |
| 25 | Comparar `↑ ←` con `← ↑` | Cuadrante superior izquierdo en la primera secuencia y sexto superior izquierdo en la segunda. |
| 26 | Comparar `↑ ← ↓ →` con `← ↑ ↓ →` | La primera acaba en el cuadrante inferior derecho. La segunda, en el sexto inferior central. |
| 27 | Con T = 500 ms, pulsar `← ↑ ↓ → → ↑ ← ←` con pausas de 300 ms | Se visitan las seis celdas y se vuelve a la superior izquierda. La secuencia se conserva durante los 2100 ms del recorrido. |
| 28 | `← ↑ ↓ → → →` | Según la propuesta para los bordes, la última flecha conserva la celda inferior derecha y su tamaño de 1/6. |
| 29 | `← ← →` | Tercio izquierdo, mitad izquierda y mitad derecha, en ese orden. El último movimiento conserva el ancho y la altura, sin paso intermedio por el centro. |
| 30 | `→ → ←` | Tercio derecho, mitad derecha y mitad izquierda, en ese orden. |
| 31 | `← ← → ← → ↑` | Las pulsaciones 2 a 5 alternan mitades izquierda, derecha, izquierda y derecha. La sexta selecciona el cuadrante superior derecho. |
| 32 | `← ←`, esperar 1100 ms con T = 1000 ms y pulsar `→` | La secuencia ha vencido. Se selecciona el tercio derecho de altura completa. |
| 33 | Pulsar `↓` una sola vez al comenzar | Se activa 2 × 2 y se ocupa la mitad inferior completa. |
| 34 | Comparar `→ ↑`, `↑ →` y `← ← → ↑` | La ventana ocupa, respectivamente, 1/6, 1/4 y 1/4 del área, siempre arriba a la derecha. |
| 35 | `↑ ← ↓ → ↑ ←` | Se recorren las cuatro celdas de 2 × 2 y se vuelve al cuadrante superior izquierdo. |
| 36 | `↑`, esperar 1100 ms con T = 1000 ms y pulsar `→ ↑` rápidamente | Se descarta la cuadrícula anterior y se termina en el sexto superior derecho. |
| 37 | `→ → →` y, en una prueba independiente, `← ← ←` | Dos tercios derechos y dos tercios izquierdos, respectivamente, a altura completa. |
| 38 | `→ → → ←` | Dos tercios izquierdos. El último movimiento conserva el ancho y la altura. |
| 39 | `→ → → →` y después `↓` | La cuarta flecha conserva los dos tercios y renueva el plazo. La quinta elige su mitad inferior. |
| 40 | `← ← → →` | La cuarta flecha amplía la mitad derecha a los dos tercios derechos. |
| 41 | `→ → →` sobre A y `←` sobre B, en un área útil de 3440 unidades de ancho | A ocupa 2293 y B ocupa 1147. Comparten el borde interior. |
| 42 | `→ → ↑ Enter Enter ←` | Cuadrante superior derecho, maximizada, cuadrante superior derecho de nuevo y tercio izquierdo a altura completa. |
| 43 | Maximizar con el botón de la ventana y pulsar Enter (solo Windows) | La ventana vuelve al tamaño que tenía antes de maximizarla. |
| 44 | `→ ← ↑` con una ventana cuyo ancho mínimo supera un tercio | Pegada al borde derecho, centrada y centrada arriba, siempre dentro del área útil. La secuencia no se interrumpe. |
| 45 | `→ ← ←` con una terminal que se ajusta por filas y columnas | Tercio derecho, central e izquierdo, con una diferencia menor que un carácter. |
| 46 | Con dos monitores, `→ ← ← ← ←` sobre una ventana del segundo | Todos los resultados quedan en el segundo monitor. |
| 47 | `→` sobre A, activar B, volver a A sin pulsar nada en B y pulsar `←` antes de T | A va al tercio izquierdo, porque el cambio de ventana cerró la secuencia. |
| 48 | `→`, arrastrar la ventana con el ratón y pulsar `←` antes de T | Tercio izquierdo, porque el movimiento manual cerró la secuencia. |
| 49 | Cambiar el atajo de una acción en Ajustes, cerrar y abrir el programa | La combinación nueva funciona sin reiniciar y se conserva. La anterior queda libre. |
| 50 | Asignar una combinación que ya usa otro programa | Se avisa de cuál es y se conserva la que había. |
| 51 | Repetir con la animación activada, y pausas de 50 ms, las secuencias de los casos 01 a 08 | El resultado final es idéntico al de los movimientos directos. |
| 52 | `→` con la animación activada | La ventana llega en menos de 200 ms y ningún borde retrocede por el camino. |
| 53 | `→` con la animación activada sobre una ventana que tarda más de 20 ms en cambiar de tamaño | Va directamente a su destino. |
| 54 | Desactivar la animación en Ajustes, o en el sistema, y pulsar `→` | Cambio directo, sin reiniciar el programa. |

Octante. En los casos 56 a 59, otra ventana ocupa ya la mitad izquierda.

| ID | Entrada o acción | Resultado esperado |
|---|---|---|
| 55 | `← ←` sobre A, `→ ←` sobre B y `→` sobre C, en un área útil de 3440 unidades de ancho. En una prueba independiente, el espejo: `→ →`, `← →` y `←` | Anchos de 1720, 860 y 860, a altura completa. Suman 3440 y comparten los bordes interiores. |
| 56 | `→ ↑` y, en una prueba independiente, `→ ← ↓` | Cuarto derecho arriba y cuarto central derecho abajo, 1/8 del área. |
| 57 | `← ↑ ↓ → → → ↑ ← ← ←` | Se visitan las ocho celdas y se vuelve a la superior izquierda. |
| 58 | a) `→ → → →` b) `← ← →` c) `→ → ↑ ←` d) `→ ↓ → ↓` | a) Cuarto derecho, mitad derecha y dos tercios derechos, y ahí se queda. b) Cuarto izquierdo, mitad izquierda y mitad derecha. c) Acaba en el cuadrante superior izquierdo. d) La celda inferior derecha no crece. |
| 59 | a) `↑ →` b) `↓ ← ←` c) `Enter →` | a) Mitad superior y cuadrante superior derecho. b) Mitad inferior y cuadrante inferior izquierdo. c) Maximizada y cuarto derecho a altura completa. |
| 60 | `→` sobre B con A en un cuadrante. En pruebas independientes, con A en un tercio, en dos tercios, a todo el ancho o maximizada | Cuarto derecho con A en un cuadrante. Tercio derecho en los demás casos. |
| 61 | `← ←` sobre A, esperar una hora y pulsar `→` sobre B | Cuarto derecho. El octante no caduca. |
| 62 | Con A en la mitad izquierda y B en un cuarto, `← → →` sobre A y después `←` sobre B | A recorre los tres tercios. B va al tercio izquierdo, porque ya no hay ninguna mitad. |
| 63 | Con A en la mitad, cerrarla, minimizarla, moverla, cambiar su tamaño o maximizarla, y pulsar `→` sobre B | Tercio derecho. Si A vuelve a su sitio, la siguiente vez será un cuarto. |
| 64 | Con A en la mitad y otra ventana maximizada encima, `→` sobre B. En una prueba independiente, con B maximizada encima de A | Tercio derecho, porque A no se ve. Cuarto derecho en la segunda, porque es B la que se aparta. |
| 65 | Con dos monitores ultrawide y A en la mitad del primero, `←` sobre una ventana del segundo | Tercio izquierdo del segundo monitor. |
| 66 | Con la animación activada, `← ←` sobre A y, antes de que llegue, `→` sobre B | B va al cuarto derecho. Si A no llega a ocupar la mitad, deja de contar. |
| 67 | Con A en la mitad, `→` sobre B, cerrar A y pulsar `←` a tiempo sobre B | Cuarto central derecho. Una secuencia empezada no cambia de cuadrícula. |

Cuadrícula de 2 × 2. En los casos 68 y 69, un monitor que no es ultrawide, con otra ventana en la mitad y sin ella.

| ID | Entrada o acción | Resultado esperado |
|---|---|---|
| 68 | a) `←` b) `→ → →` c) `← → →` | a) Mitad izquierda. b) Mitad derecha, las tres veces. c) Mitad izquierda y mitad derecha, donde se queda. |
| 69 | a) `← ↑` b) `→ ↓` c) `← ↑ → ↓ ←` d) `↑ →` e) `↓` f) `→ ↑ Enter Enter ←` | a) y b) Mitad y cuadrante. c) Recorre los cuatro cuadrantes. d) Mitad superior y cuadrante superior derecho. e) Mitad inferior. f) Cuadrante superior derecho, maximizada, de nuevo el cuadrante y mitad izquierda. |
| 70 | Con un monitor ultrawide y otro de 1920 × 1080, `← ←` en el primero y `← ← ↑ →` en el segundo | En el primero, tercio y mitad. En el segundo, mitad, la misma mitad y los dos cuadrantes superiores. |
| 71 | Elegir **Ultrawide** en Ajustes con un monitor de 1920 × 1080, y **Normal** con uno ultrawide | Tercios en el primero y mitades en el segundo, sin reiniciar. El cambio cierra la secuencia pendiente. |

Para las pruebas de milisegundos, usar un reloj simulado y eventos con tiempos explícitos. Para la comprobación manual, verificar especialmente que la primera flecha se aplica sin retraso, que las secuencias rápidas muestran cada resultado intermedio y que al vencer el tiempo la ventana permanece inmóvil.
