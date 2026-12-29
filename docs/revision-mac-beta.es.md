# Zas para Mac · revisión antes de la beta

Revisión de [`mac/heic` en 9bb7350](https://github.com/reiterstahl/zas/tree/9bb7350) contra [`main` en c49a13f](https://github.com/reiterstahl/zas/compare/c49a13f...9bb7350). Los números de línea corresponden a **9bb7350**. Los archivos Rust sin prefijo están en `crates/mac/src/`.

**Recomendación.** Antes de publicar repetiría la prueba Intel aislada. La primera tanda con Rosetta informó 25 fallos y empezó en el modo de ventana equivocado (P1). También corregiría la resolución y la reapertura, y comprobaría una descarga en Monterey antes de anunciar compatibilidad desde macOS 12. No reproduje un cierre del visor ni encontré una llamada de AppKit en los hilos de carga. Quedan riesgos que requieren una Mac para confirmarlos.

🔴 Bloquea la publicación hasta comprobar una función esencial. 🟠 Conviene resolver antes de distribuir. 🟡 Impacto acotado o caso excepcional. La gravedad indica el impacto potencial. Cada apartado separa la evidencia de lo pendiente.

## 1. Memoria, punteros e hilo principal

### Comprobado en el código

**🟠 M1 · La copia del archivo HEIC o AVIF queda fuera del presupuesto de carga.** [sistema.rs, líneas 11–30 y 58–74](https://github.com/reiterstahl/zas/blob/9bb7350/crates/mac/src/sistema.rs#L11-L74), `crates/nucleo/src/foto.rs` 119–149 y `cargador.rs` 21–23 y 99–124 del núcleo.

El núcleo conserva el archivo en un vector. `CFData::from_bytes` de objc2-core-foundation llama a [CFDataCreate](https://developer.apple.com/documentation/corefoundation/cfdatacreate(_:_:_:)), que copia esos bytes. La copia se hace antes de pedir permiso para decodificar. Así, varias vecinas pueden tener su segunda copia mientras esperan. A los bytes del archivo se suma un mapa de cuatro bytes por píxel, de hasta 1 GiB por foto aceptada. El presupuesto de 512 MiB regula la concurrencia y permite excepciones para la actual.

Para medirlo, abrir una carpeta de HEIC grandes, pasar varias veces de una foto a otra y comparar en Instruments las asignaciones de CFData y del mapa con los bytes reservados por el cargador. Está comprobada la copia. No medí el pico residente ni observé un cierre por memoria. Antes de prestar el vector a ImageIO sin copiarlo habría que demostrar su vida útil durante toda la decodificación diferida.

### Riesgos por confirmar

- **🟡 M2 · Si falla la creación del proveedor, puede quedar una referencia viva.** [imagen.rs, líneas 11–17 y 37–39](https://github.com/reiterstahl/zas/blob/9bb7350/crates/mac/src/imagen.rs#L11-L39). `Arc::into_raw` transfiere una referencia antes de `with_data(...)?`. El único que la recupera es `soltar`. [Apple describe la llamada al liberar el proveedor](https://developer.apple.com/documentation/coregraphics/cgdataprovider/init(datainfo:data:size:releasedata:)), sin precisar aquí el camino de error. Si vuelve nulo sin llamar a `soltar`, queda retenida la foto. Contar llamadas y referencias al simular fallo del constructor. Evitar una segunda liberación manual sin verificar el contrato. Si falla después, el proveedor ya existe y Rust lo suelta al salir.
- **🟠 M3 · La pantalla principal es opcional.** [ventana.rs, línea 63](https://github.com/reiterstahl/zas/blob/9bb7350/crates/mac/src/ventana.rs#L63), `delegado.rs` 153–157. Si [NSScreen.main](https://developer.apple.com/documentation/appkit/nsscreen/main) devuelve `nil`, el `expect` provoca un pánico durante el arranque dentro de una llamada de AppKit. Probar al desconectar la única pantalla o cambiar de sesión remota. No vi ese retorno en una sesión gráfica normal. Si se reproduce, diferir la preparación sin perder el pedido ni consumir `tiempos`.

### Qué revisé sin encontrar un fallo

- En `sistema.rs` 23–30 y 58–85, las dimensiones no pueden ser cero y el producto saturado se limita antes de multiplicar por cuatro. El contexto usa el paso correcto y se destruye antes de modificar o devolver el vector. En 100–108 se comprueba el tipo del valor de orientación. El hilo de ImageIO tiene su propio `autoreleasepool`.
- En `imagen.rs` 11–39, con proveedor válido el dueño conserva los píxeles aunque la ventana cambie de foto. El callback libera un `Arc<T>` con `T: Send + Sync`. En `capas.rs` 84–117, la capa y `puesta` mantienen la imagen hasta sustituirla o vaciarla.
- `lienzo.rs` 41–45, 91–107 y 198–218 restringe la vista al hilo principal, suelta el préstamo del arrastre antes de entrar en el bucle de AppKit y reenvía los cambios de tamaño a la superclase. `ventana.rs` 92 desactiva la liberación automática al cerrar. En `app.rs` 29–68, 279–305 y 309–330, los resultados vuelven por la cola principal. No ejecuté Main Thread Checker ni Address Sanitizer.

## 2. Arranque, apertura y presentación

### Comprobado con el estado del visor y el cargador real

Ejecuté los métodos de `App` en Linux con `Cargador` y PNG reales, sustituyendo la ventana, las capas, la representación de Core Graphics y la entrega de avisos. Se mide qué mapa decide mostrar el visor. La comprobación visual de Finder y AppKit queda aparte.

| Caso | 9bb7350 | Con los cambios de [#12](https://github.com/reiterstahl/zas/pull/12) y [#13](https://github.com/reiterstahl/zas/pull/13) |
|---|---|---|
| Ampliar de 64 a 256 px de ancho, tras el aviso definitivo | El cargador tiene 256, el visor conserva 64 | Ambos tienen 256 |
| Reemplazar por un PNG de 100 px y reabrir la misma ruta | Sigue el mapa de 256 | Mapa de 100 |
| Borrar el PNG y volver a entregar la ruta | Muestra la copia anterior | Error `NoEsta` |
| Pedir la ruta ausente con caché vacía | Error `NoEsta` | Error `NoEsta` |

**🟠 A1 · La ampliación puede quedarse con la foto pequeña.** [app.rs, líneas 183–206 y 238–248](https://github.com/reiterstahl/zas/blob/9bb7350/crates/mac/src/app.rs#L183-L248), 445–458 y 515–539. El núcleo devuelve la versión anterior mientras calcula la nueva (`crates/nucleo/src/cargador.rs` 184–188 y 312–315). Mostrar la anterior pone `esperando` en `None`. El mensaje definitivo queda descartado. Probar con una foto detallada en una ventana pequeña y pulsar F. Comparar el detalle con la apertura directa a pantalla completa. Medir solo el ancho del rectángulo magenta no detecta este fallo. [#12](https://github.com/reiterstahl/zas/pull/12) acepta el aviso y descarta los repetidos de la misma imagen.

**🟠 A2 · Una apertura explícita puede mostrar otra versión del archivo.** [app.rs, líneas 158–169](https://github.com/reiterstahl/zas/blob/9bb7350/crates/mac/src/app.rs#L158-L169), 218–229 y 309–317, `crates/nucleo/src/cargador.rs` 57–65 y 173–188. La caché conserva el resultado por ruta, tamaño, fondo y giro. Sobrescribir un PNG ya visto y repetir ⌘O sin cambiar la ventana. Para la variante borrada hay que entregar la ruta al visor, ya que Finder puede rechazarla antes. [#13](https://github.com/reiterstahl/zas/pull/13) invalida los resultados terminados, la copia de zoom y la animación de esa foto. Conserva el pedido adelantado inicial. Si se sustituye el archivo **durante** la lectura, el trabajo ya en curso se identifica por ruta y giro (`cargador.rs` 244–271). Queda por probar esa carrera antes de cambiar el núcleo.

### Comprobado por inspección

**🟡 A3 · En un pedido con varias fotos se usa solo la primera.** [delegado.rs, líneas 81–101](https://github.com/reiterstahl/zas/blob/9bb7350/crates/mac/src/delegado.rs#L81-L101) toma `firstObject` o el descriptor 1. `app.rs` 279–283 lee la carpeta de esa ruta. Probar con dos archivos de carpetas diferentes en una sola apertura, primero con Zas cerrado y después abierto. Si macOS agrupa los dos en un mensaje, el segundo queda fuera de la galería. Si envía mensajes separados, el posterior reemplaza el pedido. Acordar si la beta promete abrir una selección o una sola foto y sus vecinas.

### Riesgos por confirmar

- **🟠 A4 · Foto nueva con Zas minimizado.** `delegado.rs` 187–194 y `app.rs` 477–507. Minimizar en modo ventana y abrir otro archivo desde Finder. El delegado activa la app, pero con `visible == true` solo se repinta y se omite `makeKeyAndOrderFront`. Comprobar si el sistema restaura la ventana por sí solo. La prueba de otra foto con Zas abierto en `bin/probar-mac.rs` 167–175 parte de una ventana visible.
- **🟡 A5 · Reentrada al preparar la ventana.** `delegado.rs` 30–40, 94–101 y 153–168, `app.rs` 33–40 y 57–60. Un segundo pedido durante la construcción podría encontrar `tiempos` consumido y `APP` todavía vacía. `con_app` devuelve `None` y el pedido no se encola. Probar dos aperturas independientes muy seguidas, registrando recepción, instalación y ruta final. Un aviso temprano de foto lista por sí solo no prueba el problema, porque `pedir` vuelve a consultar la caché.
- **🟡 A6 · El límite de 400 ms solo rige entre vueltas.** `delegado.rs` 34–39 y 54–63. Una espera de hasta 100 ms puede comenzar justo antes del límite. La función que vacía la cola tampoco consulta el reloj. Con una primera apertura lenta y eventos continuos, medir el tiempo hasta entrar en `app.run()`. Es un límite flexible, sin bloqueo observado.

**Sin foto.** `main.rs` 35–38 instala el decodificador. La lectura anticipada está en `delegado.rs` 21–51. Sin galería se omite la espera anticipada y la bienvenida se muestra al terminar el arranque (103–122). `bin/probar-mac.rs` 176–213 repite cuatro veces el primer clic. Conviene añadir Retorno, cancelar el selector y abrir después desde Finder.

## 3. Qué se puede afirmar de macOS 12, 13 y 14

**Comprobado.** No encontré una función invocada por el visor que exija 13, 14 o posterior. Revisé las importaciones del ejecutable universal y contrasté con la disponibilidad que publica Apple los selectores de mayor riesgo. Las llamadas Objective-C se resuelven al ejecutar. El mínimo de Mach-O y las importaciones por sí solos no prueban la compatibilidad de todos los selectores.

| Uso en la rama | Primera versión según Apple |
|---|---|
| `sistema.rs` 20 y 40 | [Índice principal de ImageIO](https://developer.apple.com/documentation/imageio/cgimagesourcegetprimaryimageindex(_:)) desde 10.14 y [espacio apto para salida](https://developer.apple.com/documentation/coregraphics/cgcolorspace/supportsoutput) desde 10.12 |
| `delegado.rs` 81–95 y 144–147 | [openURLs](https://developer.apple.com/documentation/appkit/nsapplicationdelegate/application(_:open:)) desde 10.13, [fileURLValue](https://developer.apple.com/documentation/foundation/nsappleeventdescriptor/fileurlvalue) desde 10.11 y [restauración segura](https://developer.apple.com/documentation/appkit/nsapplicationdelegate/applicationsupportssecurerestorablestate(_:)) desde 12.0 |
| `delegado.rs` 115–116 y 192–193, `lienzo.rs` 232–233 | Se usa [activateIgnoringOtherApps:](https://developer.apple.com/documentation/appkit/nsapplication/activate(ignoringotherapps:)) desde 10.0. Mantenerlo mientras se admita Monterey. [activate()](https://developer.apple.com/documentation/appkit/nsapplication/activate()) exige 14 |
| `lienzo.rs` 106 y 347–355, `ventana.rs` 99–101 | [Arrastrar ventana](https://developer.apple.com/documentation/appkit/nswindow/performdrag(with:)) desde 10.11, [URL de archivo del portapapeles](https://developer.apple.com/documentation/appkit/nspasteboard/pasteboardtype/fileurl) desde 10.13 y [Dark Aqua](https://developer.apple.com/documentation/appkit/nsappearance/name-swift.struct/darkaqua) desde 10.14 |

**🟡 C1 · Pendiente en Monterey, AVIF válido puede figurar como dañado.** `sistema.rs` 14–22 y 136–165, `idioma.rs` 54 y 107. Si ImageIO devuelve una fuente nula, se sale con `Danada` antes de distinguir la falta de códec. Si reconoce el contenedor pero falla al crear la imagen, también. El aviso de códec solo aparece con fuente válida y tipo nulo. Las tres pruebas positivas de AVIF hacen `unwrap` incluso en 12. En Monterey abrir `crates/mac/muestras/velo.avif` y un HEIC de control. Verificar el texto y la recuperación con otra foto. En 13 y 14 comprobar además transparencia, orientación y perfil. No extrapolar el soporte del navegador al resultado de ImageIO.

## 4. Entrega universal, firma, disco y pruebas

### Comprobado en los artefactos de 9bb7350

Tomé el [primer intento de la ejecución 52108924502](https://github.com/reiterstahl/zas/actions/runs/52108924502/attempts/1). Ningún resultado de esa ejecución incluye los cambios propuestos aquí.

- [Disco construido en 15](https://github.com/reiterstahl/zas/actions/runs/52108924502/job/161127276287), `tools/mac/empaquetar.sh` 6–35 y `.github/workflows/mac.yml` 63–73. Inspeccioné el DMG de `usar-macos-15` con SHA-256 `a1f4139fcfbde12792b4f1498b54f23053f6907cc6289a2d56f696e294894516`. Contiene la app, el enlace a Aplicaciones y el texto bilingüe. El plist declara 1.3.2 y 12.0. Tanto x86_64 como arm64 llevan `LC_BUILD_VERSION` con mínimo 12.0 y firma. La copia instalada pasó `codesign --verify --deep --strict`. Es firma local ad hoc. La prueba no acredita Developer ID, notarización ni primera apertura con cuarentena.
- La app contiene el icono, LICENSE y LICENCIAS.txt. Generar las licencias para cada arquitectura dio el mismo listado local de 43 bibliotecas y 37 textos. El disco tiene las mismas líneas con distinto orden de bloques. Los binarios de medición y prueba quedan fuera de la app.
- Las tandas de medición en [15](https://github.com/reiterstahl/zas/actions/runs/52108924502/job/161127276312) y [26](https://github.com/reiterstahl/zas/actions/runs/52108924502/job/161127276207) registraron 11/11 aperturas de Zas en cada una de las tres fotos por sistema. Ambas apps de medición son arm64 con mínimo 12.0. En el primer intento las dos tareas restantes de 26 se cancelaron. En el [segundo intento](https://github.com/reiterstahl/zas/actions/runs/52108924502/attempts/2) también pasó el trabajo de pruebas de 26. Al cerrar esta revisión todavía faltaba el resultado de las dos tandas de interfaz.

### Hallazgos comprobados

**🔴 P1 · Falta una prueba Intel aislada para dar por buena la beta universal.** [mac.yml, líneas 79–84](https://github.com/reiterstahl/zas/blob/9bb7350/.github/workflows/mac.yml#L79-L84), `bin/probar-mac.rs` 98–113, 180–181 y 214–266. El rojo corresponde a la validación pendiente. No se demostró un cierre en Intel.

1. La tanda nativa pasó 34 controles. La última escena abre Safari y deja la foto de Zas en ventana. La tanda siguiente borra preferencias, pero no cierra el proceso anterior.
2. En la primera escena Intel se esperaba pantalla completa. La captura `usar/intel/01` muestra Zas en ventana sobre Safari, con 0,223 de magenta frente al 0,400 esperado. Las flechas y el giro cambian el contenido. Las mediciones posteriores usan referencias ya equivocadas. La prueba final da por bueno un Safari que ya estaba abierto.
3. Hubo 25 comprobaciones fallidas. Es plausible que `open` reutilizara el proceso previo. No consta la arquitectura del primer proceso. La muestra del **posterior** arranque sin foto sí dice `X86-64 (translated)`. [#17](https://github.com/reiterstahl/zas/pull/17) aísla las tandas en la máquina de CI. Repetir con ambos procesos cerrados, verificar la arquitectura del primer lanzamiento y guardar las capturas. Rosetta tampoco sustituye un ensayo en un Mac Intel físico.

**🟠 P2 · El primer clic de la prueba se puede enviar a Safari.** `bin/probar-mac.rs` 184–205 y 215–217. Las capturas Intel 29 y 30 muestran Safari. Según `en-que-anda.txt` y `registro.txt`, Zas arrancó a las 12:43:35,985 UTC y pidió poner la ventana delante a las 12:43:39,897. La prueba espera 1,5 segundos desde el retorno de `open`. El primer intento agotó el plazo y los tres siguientes pasaron. El muestreo muestra el hilo principal en el bucle de AppKit. [#18](https://github.com/reiterstahl/zas/pull/18) espera la marca `entregada` de esa apertura antes de comparar imágenes. Queda verificar el foco real.

**🟡 P3 · El mínimo se imprime, pero el filtro acepta también 13.0.** `.github/workflows/mac.yml` 70–73, `tools/mac/empaquetar.sh` 6–13 y 27–31. Sustituir una línea de la salida de `vtool` por `minos 13.0` y pasarla por el mismo `grep`. Sigue devolviendo éxito. [#15](https://github.com/reiterstahl/zas/pull/15) comprueba ambas arquitecturas contra el plist antes de crear el disco. El DMG inspeccionado cumple.

**🟠 P4 · El medidor recoge informes ajenos.** `bin/medir-mac.rs` 152–155 y 177–187, `.github/workflows/mac.yml` 131–138. Si una apertura falla, se copia todo DiagnosticReports del usuario y el flujo publica la carpeta de mediciones. En una carpeta temporal con seis entradas ficticias se copiaron las seis, incluso un informe anterior, uno de otro programa y un enlace. [#16](https://github.com/reiterstahl/zas/pull/16) conservó los dos informes recientes esperados. Esto afecta a la herramienta de medición. No observé una filtración en la ejecución revisada ni una conexión de red del visor. La acción del menú en `lienzo.rs` 262–269 delega la URL al navegador.

**🟡 P5 · Un error definitivo de hdiutil deja la carpeta temporal.** `tools/mac/empaquetar.sh` 31–43. Con un sustituto de `hdiutil` que devuelva error tres veces, el `exit 1` se ejecuta antes del borrado. Con una salida parcial que impedía el intento siguiente también quedó un DMG incompleto. [#19](https://github.com/reiterstahl/zas/pull/19) limpia los temporales al salir y conserva el disco anterior si falla la creación. El disco que inspeccioné se creó correctamente.

## 5. Primera apertura de una descarga

**🟠 L1 · Comprobado contra las guías de Apple.** `tools/mac/LEEME.txt` 6–11 y 35–40. En [Monterey](https://support.apple.com/guide/mac-help/mh40616/12.0/mac/12.0) se llama Preferencias del Sistema y la excepción está en Seguridad y privacidad → General. En 12, [13](https://support.apple.com/guide/mac-help/mh40616/13.0/mac/13.0) y [14](https://support.apple.com/guide/mac-help/mh40616/14.0/mac/14.0) se puede usar Control + clic en Finder, elegir Abrir y confirmar otra vez. Desde [Sequoia](https://developer.apple.com/news/?id=saqachfa) hay que ir a Ajustes del Sistema → Privacidad y seguridad tras intentar abrir. [Tahoe](https://support.apple.com/guide/mac-help/mh40617/26/mac/26) documenta la ventana de aproximadamente una hora y la autenticación. [#14](https://github.com/reiterstahl/zas/pull/14) separa los recorridos en español e inglés y distingue una [alerta de daño o software malicioso](https://support.apple.com/en-us/102445) del aviso esperado.

**Pendiente.** Descargar el DMG con el navegador en una cuenta sin excepción previa, arrastrar a Aplicaciones, expulsar el disco y seguir el texto sin usar Terminal. Repetir al menos en 12, 13, 14, 15 y 26. No quitar la cuarentena para esta prueba.

## Verificación local y orden de cierre

1. Repetir el paso de Rosetta con #17 y #18 en la próxima tanda de Mac. Comprobar la primera pantalla completa, el primer clic y el cierre antes de cada cambio de arquitectura.
2. Probar #12 y #13 con un PNG detallado, una ruta sobrescrita, una ausente y una animación reemplazada. Probar además la selección múltiple y la ventana minimizada. Confirmar las rutas de instalación de #14 y la validación del disco de #15. Usar #16 para acotar los informes.
3. Los ocho cambios se aplicaron juntos sobre 9bb7350 sin conflicto. Pasaron formato y comprobación de tipos de los binarios y pruebas Rust de `zas-mac` para Intel y Apple Silicon desde Linux con mínimo 12.0. Se usaron las declaraciones de TurboJPEG sin enlazar la biblioteca ni AppKit. Los ensayos con herramientas de shell simuladas figuran en cada PR. No se inició ni se canceló ninguna ejecución de Mac para esta revisión.
4. El núcleo pasó 54/54 pruebas en Linux con `cargo test --release --locked -p zas-nucleo`. En depuración fallan tres pruebas por resta con desbordamiento en `crates/nucleo/src/escalar.rs` 318. Repetí sobre `main` y fallaron las mismas tres. El núcleo quedó intacto.
