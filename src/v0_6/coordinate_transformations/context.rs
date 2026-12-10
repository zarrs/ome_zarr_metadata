use validatrix::{Accumulator, DiagnosticError, Key, Level};

use crate::NDim;
use crate::v0_6::CoordinateSystem;
use crate::v0_6::coordinate_systems::find_system;

use super::{
    Bijection, CoordinateSystemRef, Sequence, SubTransform, Transform, TransformDimensions,
    TransformType,
};

pub(super) struct LocalDimensions<'a> {
    systems: &'a [CoordinateSystem],
}

impl<'a> LocalDimensions<'a> {
    pub(super) fn new(systems: &'a [CoordinateSystem]) -> Self {
        Self { systems }
    }

    pub(super) fn bind(
        &self,
        accum: &mut Accumulator,
        dimensions: TransformDimensions,
        input: Option<&CoordinateSystemRef>,
        output: Option<&CoordinateSystemRef>,
    ) -> Result<TransformDimensions, DiagnosticError> {
        let input = self.resolve(accum, "input", input)?;
        let output = self.resolve(accum, "output", output)?;
        let was_possible = dimensions.is_possible();
        let bound = dimensions.bind(input.map(NDim::ndim), output.map(NDim::ndim));

        if was_possible && !bound.is_possible() {
            match (input, output) {
                (Some(input), Some(output)) => accum.diagnose(
                    Level::Error,
                    format_args!(
                        "transformation is not compatible with input coordinate system \
                         '{}' ({}D) and output coordinate system '{}' ({}D)",
                        input.name,
                        input.ndim(),
                        output.name,
                        output.ndim(),
                    ),
                )?,
                (Some(system), None) | (None, Some(system)) => {
                    let key = if input.is_some() { "input" } else { "output" };
                    accum.diagnose_at(
                        key,
                        Level::Error,
                        format_args!(
                            "transformation {key} rank is incompatible with coordinate system '{}' ({}D)",
                            system.name, system.ndim(),
                        ),
                    )?;
                }
                (None, None) => {}
            }
        }
        Ok(bound)
    }

    fn resolve(
        &self,
        accum: &mut Accumulator,
        key: &'static str,
        reference: Option<&CoordinateSystemRef>,
    ) -> Result<Option<&'a CoordinateSystem>, DiagnosticError> {
        let Some(name) = reference.and_then(CoordinateSystemRef::as_local) else {
            return Ok(None);
        };
        let system = find_system(self.systems, name);
        if system.is_none() {
            accum.with_key(key, |a| {
                a.diagnose_at(
                    "name",
                    Level::Error,
                    format_args!("unknown coordinate system '{name}'"),
                )
            })?;
        }
        Ok(system)
    }

    pub(super) fn transform(
        &self,
        accum: &mut Accumulator,
        transform: &Transform,
    ) -> Result<TransformDimensions, DiagnosticError> {
        match transform {
            Transform::Sequence(sequence) => {
                let mut children = Vec::with_capacity(sequence.transformations.len());
                for (i, child) in sequence.transformations.iter().enumerate() {
                    children.push(self.child(
                        accum,
                        &["transformations".into(), i.into()],
                        child,
                    )?);
                }
                let (dimensions, conflict) = Sequence::compose(children);
                if let Some(child) = conflict
                    && sequence.dimensions().is_possible()
                {
                    accum.with_key("transformations", |a| Sequence::report_join(a, child))?;
                }
                Ok(dimensions)
            }
            Transform::Bijection(bijection) => {
                let forward = self.child(accum, &["forward".into()], &bijection.forward)?;
                let inverse = self.child(accum, &["inverse".into()], &bijection.inverse)?;
                let both_possible = forward.is_possible() && inverse.is_possible();
                let dimensions = forward.intersect_preserved_ranks(inverse);
                if both_possible
                    && !dimensions.is_possible()
                    && bijection.dimensions().is_possible()
                {
                    Bijection::report_rank_conflict(accum)?;
                }
                Ok(dimensions)
            }
            Transform::ByDimension(by_dimension) => {
                let mut dimensions = by_dimension.axis_dimensions();
                for (i, item) in by_dimension.transformations.iter().enumerate() {
                    let child = self.child(
                        accum,
                        &["transformations".into(), i.into(), "transformation".into()],
                        &item.transformation,
                    )?;
                    if !item.fits(&child) {
                        if child.is_possible() && item.fits(&item.transformation.dimensions()) {
                            accum.with_keys(&["transformations".into(), i.into()], |a| {
                                item.report_rank_conflict(a, &child)
                            })?;
                        }
                        dimensions = TransformDimensions::IMPOSSIBLE;
                    }
                }
                Ok(dimensions)
            }
            _ => Ok(transform.dimensions()),
        }
    }

    fn child(
        &self,
        accum: &mut Accumulator,
        keys: &[Key],
        child: &SubTransform,
    ) -> Result<TransformDimensions, DiagnosticError> {
        let mut dimensions = TransformDimensions::IMPOSSIBLE;
        accum.with_keys(keys, |a| {
            let from_parameters = self.transform(a, &child.transform)?;
            dimensions = self.bind(
                a,
                from_parameters,
                child.input.as_ref(),
                child.output.as_ref(),
            )?;
            Ok(())
        })?;
        Ok(dimensions)
    }
}

pub(super) fn visit_nested_references<'a>(
    transform: &'a Transform,
    visit: &mut impl FnMut(&'a CoordinateSystemRef),
) {
    let mut visit_child = |child: &'a SubTransform| {
        child
            .input
            .iter()
            .chain(&child.output)
            .for_each(&mut *visit);
        visit_nested_references(&child.transform, visit);
    };
    match transform {
        Transform::Sequence(sequence) => sequence.transformations.iter().for_each(visit_child),
        Transform::ByDimension(by_dimension) => {
            for item in &by_dimension.transformations {
                visit_child(&item.transformation);
            }
        }
        Transform::Bijection(bijection) => {
            visit_child(&bijection.forward);
            visit_child(&bijection.inverse);
        }
        _ => {}
    }
}
