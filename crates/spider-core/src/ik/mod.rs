//! Cinemática inversa: 2 ossos (lei dos cossenos) e FABRIK.
pub mod fabrik;
pub mod two_bone;

/// Entrada inválida (nunca acontece com entradas finitas e comprimentos > 0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IkError {
    /// Comprimento de osso zero, negativo ou não finito.
    InvalidLength,
    /// Ponto, alvo ou parâmetro não finito.
    NonFinite,
    /// Cadeia com menos de 2 pontos.
    ChainTooShort,
}

impl core::fmt::Display for IkError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            IkError::InvalidLength => write!(f, "comprimento de osso inválido"),
            IkError::NonFinite => write!(f, "valor não finito"),
            IkError::ChainTooShort => write!(f, "cadeia precisa de ao menos 2 pontos"),
        }
    }
}

impl std::error::Error for IkError {}
