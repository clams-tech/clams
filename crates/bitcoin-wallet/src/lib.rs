#![doc = "Validated Bitcoin wallet definitions, bounded script derivation and validated discovery targets. Modules: `definition` (descriptors, xpubs and fixed addresses to wallet members and script batches) and `discovery` (gap limits and the bounded derivation range of a scan). It performs no backend queries, clock reads or accounting classification."]
pub mod definition;
pub mod discovery;
