<p align="center"><img src="assets/icon.svg" width="88" alt=""></p>

<h1 align="center">Redline</h1>

<p align="center">Un modo rendimiento para Fortnite en Linux que se quita igual que se pone.</p>

<p align="center"><img src="docs/pista.png" width="860" alt="Pantalla principal de Redline"></p>

Redline lanza Fortnite con el PC preparado para jugar y, cuando cierras el juego, devuelve el sistema al estado en el que estaba. No lo da por hecho: antes de tocar nada saca una "foto" de todos los valores que puede cambiar y, al terminar, la compara con el estado final. Si algo no coincide, te lo dice.

No inyecta nada en el juego ni lee su memoria. Solo cambia ajustes del sistema, del lanzador de Epic y del `GameUserSettings.ini`.

> Redline no es de Epic Games ni está afiliado a ella. Fortnite es una marca de Epic Games, Inc.

## Qué hace

Al pulsar **Jugar**:

| Ajuste | Por qué |
|---|---|
| Ventilador al máximo (portátiles ASUS) | En un portátil, el calor es lo primero que limita. |
| Límite térmico de la CPU (desfase TCC) | Algunas BIOS frenan la CPU a 85 °C aunque aguante 100. Redline nunca lo deja a menos de 8 °C del apagado de emergencia. |
| CPU en `performance` y perfil de energía de rendimiento | La CPU no pierde tiempo subiendo de frecuencia. |
| Planificador sched_ext LAVD en modo gaming | Si el kernel lo trae (CachyOS, por ejemplo). |
| Prioridad para el juego | Regla temporal de ananicy-cpp. |
| GPU dedicada sin suspensión, GPU AMD a reloj alto | Sin bajadas de reloj en mitad del combate. |
| WiFi sin ahorro de energía | El ahorro de energía provoca picos de ping de 100 ms o más. |
| Caché de shaders de 10 GB, NVIDIA Reflex, ntsync | Se pasan al juego como variables de entorno del lanzador. |
| Ajustes gráficos del juego | Límite de FPS igual a los Hz del monitor, hierba y sombras fuera, etc. |

Cada ajuste se puede desactivar en la pestaña **Plan**. Los que el equipo no admite salen en gris con el motivo.

Al cerrar Fortnite, desde Redline o desde el propio juego, se deshace todo en orden inverso.

## La IA (Groq)

Con una clave de [Groq](https://console.groq.com/keys) (tiene un nivel gratuito), **Analizar con IA** envía al modelo una descripción del equipo y lo que se ha medido en tus partidas: modelo de CPU y GPU, temperaturas, frenazos térmicos y FPS por fase de la partida. El modelo elige ajustes del catálogo de Redline y explica por qué.

La IA no puede ejecutar nada. Su respuesta es solo una selección del catálogo, y Redline la valida antes de usarla: descarta los ajustes que no existen, limita los valores a rangos seguros e ignora las claves del juego que no estén en la lista. No se envían tu nombre de usuario, tus rutas ni tu cuenta de Epic. La clave se guarda en `~/.config/redline/config.json` con permisos `600`.

<p align="center"><img src="docs/plan.png" width="860" alt="Pestaña Plan"></p>

## FPS de verdad, sin tocar el juego

Cada línea del log de Fortnite empieza por `[hora][fotograma % 1000]`. Con dos líneas cercanas, fotogramas transcurridos entre tiempo transcurrido da los FPS medios de ese tramo. Redline lo calcula segundo a segundo y lo separa por partida y por fase (espera, autobús, tormenta, final). Así ves cuánto cambia de verdad, también en las partidas que jugaste antes de instalarlo.

<p align="center"><img src="docs/partidas.png" width="860" alt="Pestaña Partidas"></p>

Ejemplo real, en un ASUS GL553VD (i5-7300HQ, GTX 1050, monitor de 120 Hz), Battle Royale en modo Rendimiento:

| | Sin modo | Con modo |
|---|---|---|
| FPS medios en la tormenta | 59 | 74–77 |
| Espera previa | 29 | 79–80 |
| Tirones por minuto | 17 | 5–9 |

Lo que no arregla: en ese equipo el límite es la CPU (4 núcleos sin hyperthreading). Con 120 FPS como objetivo, sigue por debajo la mayor parte del tiempo. Redline te enseña dónde está el límite. No hace milagros.

## Seguridad

- Los cambios de sistema los hace un pequeño script de shell ([`helper.sh`](src-tauri/src/helper.sh)) que se arranca una vez por sesión con `pkexec`. Solo puede escribir en una lista cerrada de archivos de `/sys` y en `/etc/ananicy.d/99-redline.rules`.
- Guarda una pila para deshacer antes de cada cambio. Si Redline se cierra o se cuelga a mitad de la partida, el script lo nota (se cierra su entrada) y lo deshace todo él solo.
- Si reinicias con el modo puesto, los valores del kernel vuelven solos a los de arranque, y Redline restaura el resto la próxima vez que lo abras.

## Requisitos

- Linux con Fortnite instalado desde el [Epic Games Launcher para Linux](https://store.epicgames.com/) (beta de diciembre de 2026). Con Heroic debería abrir el juego (sin probar todavía), pero sin los ajustes que van por variables de entorno.
- polkit (`pkexec`), `iw`, `powerprofilesctl`. Opcionales: `scxctl` (sched_ext) y `ananicy-cpp`.
- Para compilar: Rust 1.85+, Node 20+, pnpm y las dependencias de [Tauri 2](https://v2.tauri.app/start/prerequisites/).

## Instalar

Descarga el AppImage, el `.deb` o el `.rpm` de [Releases](../../releases).

O compílalo:

```sh
pnpm install
pnpm tauri build
```

## Licencia

GPL-3.0-or-later. Fuentes Barlow y JetBrains Mono bajo SIL Open Font License (`src/fonts/`).

Hecho por VicStyles.
