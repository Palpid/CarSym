# Decisiones previas a H2: multiusuario y tráfico real

Fecha: 2026-12-08. Decisiones del propietario. Sin tareas todavía: se planifican al cerrar H1.

## Multiusuario

- Red P2P sin servidor central, abierta también a desconocidos por internet.
- Cada equipo aporta capacidad: simula su vehículo y parte del tráfico cercano.
- Librería candidata: iroh (Rust, MIT/Apache-2.0). Hacen falta puntos de encuentro y relés, que pueden ser varios.
- Limitación aceptada al decidir: sin árbitro no se pueden impedir del todo las trampas.
- Antes de portar el tráfico: prototipo de autoridad repartida entre dos equipos (reloj, propiedad de cada vehículo, choques entre equipos, relevo cuando alguien se va).

## Tráfico

- Objetivo: datos reales (volúmenes, horas punta) con semáforos y vehículos que reaccionan.
- Primera zona: Eixample de Barcelona, unas 4x4 manzanas.
- Calles desde OpenStreetMap convertidas a OpenDRIVE. SUMO solo como herramienta previa de preparación de datos; el núcleo Rust sigue siendo la autoridad.
- Datos encontrados: intensidad media diaria (OMC) y estado del tráfico por tramos en tiempo real (Open Data BCN).
- No encontrados: aforos horarios y ciclos semafóricos; habrá que estimarlos.
- Pendiente: leer las licencias de los datos de Barcelona y de OpenStreetMap antes de usarlos o distribuirlos.
