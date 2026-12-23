# ADR 0001 — Perimetro v0.1 ridotto e sequenza

Decisione: v0.1 = core headless (core-project, core-media) + CLI + asset
browser + convertitore batch + MetaFix. Player istantaneo e quick-trim
spostati dopo la validazione del core su file reali.

Perché: la v0.1 del piano originale era già un prodotto intero; il
differenziatore (asset browser stile Eagle + manifest licenze) e l'utilità
immediata (batch convert, pulizia metadati) validano core e sidecar FFmpeg
con il minimo rischio. Windows prioritario, Android garantito da core pulito
e CI dedicata.
