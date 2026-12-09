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

#[cfg(test)]
mod tests {
    use super::*;
    use validatrix::Validate;

    #[test]
    fn zero_allowed() {
        ValidNum(0.0).validate().unwrap();
    }
}
