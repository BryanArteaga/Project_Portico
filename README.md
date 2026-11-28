# Pórtico

Extender, no duplicar, la pantalla de un host Void Linux con niri + Noctalia usando una tablet Android por USB. El video va de la PC a la tablet y el toque vuelve a la PC como un monitor táctil más.

Estado: en planificación. Las decisiones están cerradas, pero todavía no hay workspace, binarios, reglas udev instaladas ni APK compilada.

## Documentos

| Documento | Para qué sirve |
|---|---|
| [CONTEXTO.md](docs/CONTEXTO.md) | Por qué existe, qué vamos a hacer, qué no y cómo se ve el producto terminado |
| [DECISIONES.md](docs/DECISIONES.md) | Decisiones técnicas cerradas y el motivo de cada una |
| [FASES.md](docs/FASES.md) | Fases, progreso, cómo empezamos y cómo terminamos |
| [ARQUITECTURA.md](docs/ARQUITECTURA.md) | Componentes, flujos y fronteras entre crates |
| [PROTOCOLO.md](docs/PROTOCOLO.md) | Formato del wire, mensajes y reglas de negociación |
| [COMPATIBILIDAD.md](docs/COMPATIBILIDAD.md) | Dispositivos, perfiles y matriz de pruebas |
| [OPERACION.md](docs/OPERACION.md) | Prechequeo, reglas udev, build, ejecución y rollback |
| [PRUEBAS.md](docs/PRUEBAS.md) | Estrategia de pruebas y criterios de aceptación |
| [RIESGOS.md](docs/RIESGOS.md) | Riesgos, mitigaciones y disparadores |

## Línea base

La tablet de referencia es una HUAWEI AGS-L03 con Android 7.0, pantalla 800×1280 a 60 Hz y USB 2.0. Si Pórtico funciona ahí, con versiones superiores debería funcionar mejor.

Ruta local: `/home/brste/Project/Project_Portico`.
