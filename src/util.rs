use validatrix::{Accumulator, DiagnosticError, Level, Validate};

#[derive(Debug, Clone, Copy)]
pub(crate) struct ValidNum(pub f64);

impl Validate for ValidNum {
    fn validate_inner(&self, accum: &mut Accumulator) -> Result<(), DiagnosticError> {
        if self.0.is_nan() {
            accum.diagnose(Level::Error, "NaN is not allowed")?;
        } else if self.0.is_infinite() {
            accum.diagnose(Level::Error, "infinity is not allowed")?;
        }
        Ok(())
    }
}

/// A validator that fails on warnings as well as errors.
#[cfg(test)]
pub(crate) fn strict_warning_validator() -> validatrix::Validator {
    use validatrix::{Policy, Validator};

    Validator::new(Policy::new(Level::Warning, Level::Warning, Level::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use validatrix::Validate;

    #[test]
    fn zero_allowed() {
        ValidNum(0.0).validate().unwrap();
    }
}
