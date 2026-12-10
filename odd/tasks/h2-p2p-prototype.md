# Prototipo P2P de dos equipos

Rama: `feature/h2-p2p-prototype` (desde `develop`). Decisiones de origen: `odd/tasks/h2-traffic-p2p-decisions.md`.

## Objetivo

Demostrar con medidas que dos equipos pueden conducir en el mismo mundo sin servidor central: cada uno manda sobre su vehículo, un nodo coordina el reloj y la pertenencia, y los choques entre equipos tienen una regla definida. Sirve para decidir la arquitectura antes de portar el tráfico.

## Reglas

Directivas D01–D12 y `AGENTS.md`. El núcleo (`sim-core`, `sim-physics`, `sim-api`) no depende de la red: la red vive en un crate aparte y el cortafuegos de dependencias se amplía solo para él. Las pruebas no contactan con relés ni servicios públicos. Test primero cuando sea comprobable.

## Tareas

- [ ] P2P-1 Crate `sim-net` con transporte iroh (MIT/Apache-2.0): identidad, invitación por código, conexión directa entre dos procesos en la misma máquina y en la red local, sin relés externos.
- [ ] P2P-2 Protocolo versionado y acotado: entrada, pertenencia, reloj, estado de vehículos propios; mensajes hostiles rechazados.
- [ ] P2P-3 Autoridad repartida: cada nodo simula su vehículo; el vecino lo ve interpolado; coordinador elegido con relevo si se cae.
- [ ] P2P-4 Choques entre vehículos de equipos distintos: regla elegida con evidencia y medida de la discrepancia.
- [ ] P2P-5 Medidas: latencia, ancho de banda, deriva de reloj, comportamiento con pérdida y retardo simulados; informe con la recomendación para H2.

## Criterios de aceptación

- Dos procesos se conectan con un código y ven el vehículo del otro moverse.
- Si el coordinador muere, el otro nodo continúa.
- Un mensaje malformado o hostil no tumba al nodo.
- El informe dice qué funciona, qué no y qué cuesta.

## Pendiente

- Prueba con dos máquinas reales y con routers de por medio.
- Trampas y confianza entre desconocidos.

## Evidence (P2P-1..P2P-5)

- Commits: 5116c56, 5471266, 0899418, c296406, ab7bea2 on feature/h2-p2p-prototype.
- Parent verification: bash ci/check.sh -> PASSED: every check ran (fmt, clippy, tests, network isolation, G01).
- Measurements (localhost, simulated impairment): app RTT ~2.5 ms; ~3.9 KB/s per peer at 20 Hz; contact-tick gap 1/7/13/16 ticks at 0/100/200/200+jitter+5% loss; replica error after impact 0.06/0.48/0.90 m; coordinator failover after 1.5 s silence.
- Limits: only 2 nodes at runtime; no reconnect after failover; no NAT/relay/real-network test; no cheat prevention; replica cannot be kinematic (sim-physics lacks set-velocity).
- Route: delegated direct (writer). Native review: not run.
- Next: real two-machine test over NAT; collision-consistency decision; then H2 traffic.
