# KerygmaFlow — Metodología ODD (Outcome & Observability-Driven Development)

KerygmaFlow se construye combinando **Vertical Slice Architecture** con **ODD (Outcome-Driven + Observability-Driven Development)**: cada slice no se considera terminado por "tener código", sino por demostrar un **resultado observable, medible y verificable** en pruebas automatizadas.

## Ciclo ODD por Slice

1. **Outcome (Resultado de Negocio/Escenario):** Qué capacidad real del predicador queda operativa de extremo a extremo.
2. **Observable Invariants (Invariantes Observables):** Qué señales deterministas (`StageDelta`, `DecisionTrace`, tiempos en µs, tamaño en bytes, zero-copy) deben cumplirse sin excepción.
3. **Deterministic Verification (Gate):** Suite de tests (`cargo test`, pruebas de latencia/tamaño y escenarios de sermón completo) en verde antes de avanzar al siguiente slice.

## Mapa de Slices y Gates ODD

| Slice | Outcome Principal | Invariantes Observables (ODD) | Gate |
| :--- | :--- | :--- | :--- |
| **Slice 0** | Core Zero-Copy funcional (`kf-domain`, `kf-bible`, `kf-engine`) | Binario `.kfb` mapeado con `memmap2` + `rkyv` (acceso O(1) sin copias), índice `fst`, grafo CSR, parser determinista ES, máquina de estados estricta `N -> N+1` con histéresis (~300ms) y `DecisionTrace` auditable. | `cargo test` 100% verde |
| **Slice 1** | Puente UniFFI + Motor Visual CMP (macOS doble ventana) | `StageDelta` compactos cruzando FFI, 4 templates vivos en Skia/Metal a 60–120 fps, simulador de voz + controles tipográficos en tiempo real. | Build Apple Silicon + demo 2 ventanas |
| **Slice 2** | Persistencia `redb` + Proyección Inalámbrica `/stage` | Presets y sermones `.kerygma` en `redb`, WebSocket `< 15ms` en LAN replicando `ThemeConfig` + QR en consola. | Tests `kf-storage` + `kf-stage-server` |
| **Slice 3** | Audio Real Zero-Copy (`rtrb` + VAD + STT) + iOS/Android | Ring Buffer lock-free sin allocs en callback de audio, latencia extremo a extremo `< 400ms`, AirPlay (`UIWindowScene`) y Cast (`Presentation`). | Benchmarks de latencia + apps móviles |
