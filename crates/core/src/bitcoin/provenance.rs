#![doc = "Evidence subjects and uses recorded for Bitcoin normalization."]
use super::BitcoinNormalizationError;
use ::bitcoin::OutPoint;
use clams_bitcoin::EvidenceRef;

#[doc = r" The transaction component supported by retained evidence."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BitcoinEvidenceSubject {
    #[doc = r" The current raw transaction observation."]
    Transaction,
    #[doc = r" The previous output, or its full creating transaction, used to bind an input."]
    PreviousOutput(OutPoint),
    #[doc = r" Ownership of an input's previous output."]
    InputOwnership(OutPoint),
    #[doc = r" Purpose of an input."]
    InputPurpose(OutPoint),
    #[doc = r" Ownership of a current transaction output."]
    OutputOwnership(u32),
    #[doc = r" Purpose of a current transaction output."]
    OutputPurpose(u32),
}

#[doc = r" Canonical evidence retained for one transaction component."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitcoinEvidenceUse {
    pub(super) subject: BitcoinEvidenceSubject,
    pub(super) evidence: Vec<EvidenceRef>,
}

impl BitcoinEvidenceUse {
    #[doc = r" Returns the component supported by this evidence."]
    #[must_use]
    pub const fn subject(&self) -> &BitcoinEvidenceSubject {
        &self.subject
    }

    #[doc = r" Returns sorted, deduplicated record references."]
    #[must_use]
    pub fn evidence(&self) -> &[EvidenceRef] {
        &self.evidence
    }
}

#[doc = r" Audit provenance retained outside the accounting journal model."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BitcoinNormalizationProvenance {
    pub(super) evidence: Vec<BitcoinEvidenceUse>,
}

impl BitcoinNormalizationProvenance {
    #[doc = r" Returns evidence in transaction, input, then output order."]
    #[must_use]
    pub fn evidence(&self) -> &[BitcoinEvidenceUse] {
        &self.evidence
    }
}

pub(super) struct ProvenanceBuilder {
    uses: Vec<BitcoinEvidenceUse>,
    retained: usize,
    maximum: usize,
}

impl ProvenanceBuilder {
    pub(super) const fn new(maximum: usize) -> Self {
        Self {
            uses: Vec::new(),
            retained: 0,
            maximum,
        }
    }

    pub(super) fn push(
        &mut self,
        subject: BitcoinEvidenceSubject,
        mut evidence: Vec<EvidenceRef>,
    ) -> Result<(), BitcoinNormalizationError> {
        evidence.sort_unstable();
        evidence.dedup();
        self.charge(evidence.len())?;
        if !evidence.is_empty() {
            self.uses.push(BitcoinEvidenceUse { subject, evidence });
        }
        Ok(())
    }

    #[doc = r" Retains an already sorted, unique inventory or ownership summary."]
    pub(super) fn push_canonical(
        &mut self,
        subject: BitcoinEvidenceSubject,
        evidence: &[EvidenceRef],
    ) -> Result<(), BitcoinNormalizationError> {
        self.charge(evidence.len())?;
        if !evidence.is_empty() {
            self.uses.push(BitcoinEvidenceUse {
                subject,
                evidence: evidence.to_vec(),
            });
        }
        Ok(())
    }

    fn charge(&mut self, count: usize) -> Result<(), BitcoinNormalizationError> {
        let retained = self.retained.checked_add(count).ok_or(
            BitcoinNormalizationError::TooManyEvidenceReferences {
                maximum: self.maximum,
            },
        )?;
        if retained > self.maximum {
            return Err(BitcoinNormalizationError::TooManyEvidenceReferences {
                maximum: self.maximum,
            });
        }
        self.retained = retained;
        Ok(())
    }

    pub(super) fn finish(self) -> BitcoinNormalizationProvenance {
        BitcoinNormalizationProvenance {
            evidence: self.uses,
        }
    }
}
