#![doc = "Bitcoin transaction observation from a single source."]
use super::{
    CoinbaseDisposition, CollaborativeAllocation, Confirmation, ConnectionId, FactsError,
    InputFact, Network, OutputEvidence, OutputFact, OutputPurpose, Ownership, OwnershipScope,
    Transaction, TransactionObservation, TransactionProvenance, Txid, is_proven_burn,
    known_input_total, output_total, validate_allocation, validate_inputs, validate_outputs,
    validate_ownership,
};
use crate::serialized_index;

impl TransactionObservation {
    #[doc = r" Derives transaction facts from an actual transaction and validated prevouts."]
    #[doc = r""]
    #[doc = r" `outputs` must cover every transaction output exactly once. Every ordinary"]
    #[doc = r" input must have exactly one previous-output binding. Coinbase"]
    #[doc = r" transactions must have none. Input amounts may be omitted when the"]
    #[doc = r" previous transaction is not in evidence; whole-transaction conservation"]
    #[doc = r" is checked only when every input amount is known. Provably unspendable"]
    #[doc = r" outputs are always classified as burns. Ownership claims must refer to"]
    #[doc = r" the complete scope."]
    #[doc = r" In particular, [`Ownership::OutsideScope`] asserts exclusion across all"]
    #[doc = r" supplied connections, independently of `source`. Translate source-local"]
    #[doc = r#" "not mine" results to [`Ownership::Unknown`] unless the caller has"#]
    #[doc = r" established that exclusion. These are caller assertions; this constructor"]
    #[doc = r" validates scope membership but cannot independently prove non-ownership."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`FactsError`] for a missing or extra binding, inconsistent scope,"]
    #[doc = r" invalid burn claim, invalid amount, or incomplete allocation."]
    pub fn from_transaction(
        source: ConnectionId,
        network: Network,
        transaction: &Transaction,
        confirmation: Option<Confirmation>,
        ownership_scope: OwnershipScope,
        evidence: crate::bitcoin::TransactionEvidence,
    ) -> Result<Self, FactsError> {
        let crate::bitcoin::TransactionEvidence {
            mut prevouts,
            outputs,
            allocation,
        } = evidence;
        if !ownership_scope.contains(source) {
            return Err(FactsError::SourceOutsideOwnershipScope {
                observation_source: source,
            });
        }
        if transaction.input.is_empty() {
            return Err(FactsError::EmptyInputs);
        }
        if transaction.output.is_empty() {
            return Err(FactsError::EmptyOutputs);
        }

        prevouts.sort_by_key(|evidence| evidence.fact.previous_output);
        let inputs = if transaction.is_coinbase() {
            if !prevouts.is_empty() {
                return Err(FactsError::CoinbaseHasPrevoutEvidence);
            }
            Vec::new()
        } else {
            let mut expected = transaction
                .input
                .iter()
                .map(|input| input.previous_output)
                .collect::<Vec<_>>();
            expected.sort_unstable();
            let actual = prevouts
                .iter()
                .map(|evidence| evidence.fact.previous_output)
                .collect::<Vec<_>>();
            if expected != actual {
                return Err(FactsError::PrevoutShapeMismatch);
            }
            prevouts.into_iter().map(|evidence| evidence.fact).collect()
        };

        let output_facts = bind_outputs(transaction, outputs, &ownership_scope)?;

        for input in &inputs {
            validate_ownership(input.ownership, &ownership_scope)?;
        }
        validate_inputs(&inputs)?;
        validate_outputs(&output_facts)?;
        if !transaction.is_coinbase() && inputs.iter().all(|input| input.amount_sats.is_some()) {
            let total_inputs = known_input_total(&inputs)?;
            let total_outputs = output_total(&output_facts)?;
            if total_outputs > total_inputs {
                return Err(FactsError::OutputsExceedInputs {
                    total_inputs_sats: total_inputs,
                    total_outputs_sats: total_outputs,
                });
            }
        }
        if let Some(allocation) = &allocation {
            validate_allocation(
                &inputs,
                &output_facts,
                if transaction.is_coinbase() {
                    CoinbaseDisposition::Coinbase
                } else {
                    CoinbaseDisposition::Ordinary
                },
                &ownership_scope,
                allocation,
            )?;
        }

        Ok(Self {
            source,
            network,
            txid: transaction.compute_txid(),
            confirmation,
            inputs,
            outputs: output_facts,
            ownership_scope,
            allocation,
            provenance: TransactionProvenance {
                version: transaction.version.0,
                lock_time: transaction.lock_time.to_consensus_u32(),
                explicitly_rbf: transaction.is_explicitly_rbf(),
                coinbase: transaction.is_coinbase(),
            },
        })
    }

    #[doc = r" Returns the connection that supplied this observation."]
    #[must_use]
    pub const fn source(&self) -> ConnectionId {
        self.source
    }

    #[doc = r" Returns the asserted Bitcoin network."]
    #[must_use]
    pub const fn network(&self) -> Network {
        self.network
    }

    #[doc = r" Returns the derived transaction ID."]
    #[must_use]
    pub const fn txid(&self) -> Txid {
        self.txid
    }

    #[doc = r" Returns the active-chain confirmation assertion, if supplied."]
    #[must_use]
    pub const fn confirmation(&self) -> Option<&Confirmation> {
        self.confirmation.as_ref()
    }

    #[doc = r" Returns canonical input facts."]
    #[must_use]
    pub fn inputs(&self) -> &[InputFact] {
        &self.inputs
    }

    #[doc = r" Returns canonical output facts."]
    #[must_use]
    pub fn outputs(&self) -> &[OutputFact] {
        &self.outputs
    }

    #[doc = r" Returns the complete ownership scope for transaction-bound evidence."]
    #[must_use]
    pub const fn ownership_scope(&self) -> &OwnershipScope {
        &self.ownership_scope
    }

    #[doc = r" Returns an explicit collaborative allocation, if supplied."]
    #[must_use]
    pub const fn allocation(&self) -> Option<&CollaborativeAllocation> {
        self.allocation.as_ref()
    }
}

fn bind_outputs(
    transaction: &Transaction,
    mut outputs: Vec<OutputEvidence>,
    ownership_scope: &OwnershipScope,
) -> Result<Vec<OutputFact>, FactsError> {
    outputs.sort_by_key(OutputEvidence::vout);
    if outputs.len() != transaction.output.len() {
        return Err(FactsError::OutputEvidenceCountMismatch {
            expected: transaction.output.len(),
            actual: outputs.len(),
        });
    }
    let mut output_facts = Vec::with_capacity(outputs.len());
    for (index, (txout, evidence)) in transaction.output.iter().zip(outputs).enumerate() {
        let expected_vout = serialized_index(index, "output index")?;
        if evidence.vout != expected_vout {
            return Err(FactsError::InvalidOutputSequence {
                expected_vout,
                actual_vout: evidence.vout,
            });
        }
        validate_ownership(evidence.ownership, ownership_scope)?;
        let purpose = if is_proven_burn(&txout.script_pubkey) {
            match evidence.purpose {
                OutputPurpose::Specialized(purpose) => {
                    return Err(FactsError::ProvenBurnMarkedSpecialized {
                        vout: evidence.vout,
                        purpose,
                    });
                }
                OutputPurpose::Ordinary | OutputPurpose::Unknown | OutputPurpose::Burn => {
                    OutputPurpose::Burn
                }
            }
        } else {
            if evidence.purpose == OutputPurpose::Burn {
                return Err(FactsError::SpendableOutputMarkedBurn {
                    vout: evidence.vout,
                });
            }
            evidence.purpose
        };
        let ownership = if purpose == OutputPurpose::Burn {
            if matches!(evidence.ownership, Ownership::Owned(_)) {
                return Err(FactsError::BurnOutputMarkedOwned {
                    vout: evidence.vout,
                });
            }
            Ownership::OutsideScope
        } else {
            evidence.ownership
        };
        output_facts.push(OutputFact::with_purpose(
            evidence.vout,
            txout.value.to_sat(),
            ownership,
            purpose,
        ));
    }

    Ok(output_facts)
}
