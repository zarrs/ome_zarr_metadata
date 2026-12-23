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

/// Visit every reference nested in `transform`, with the reference it is linked to.
///
/// Children of a `sequence` or `bijection` map between the parent's endpoints, so their references are
/// all linked to `anchor`.
/// A `byDimension` child acts on a subset of axes, so its references are linked to each other but not
/// to the parent's.
/// If there is no `anchor`, the first reference visited becomes the anchor and is linked to itself.
pub(super) fn visit_nested_references<'a>(
    transform: &'a Transform,
    anchor: &mut Option<&'a CoordinateSystemRef>,
    visit: &mut impl FnMut(&'a CoordinateSystemRef, &'a CoordinateSystemRef),
) {
    match transform {
        Transform::Sequence(sequence) => {
            for child in &sequence.transformations {
                visit_child_references(child, anchor, visit);
            }
        }
        Transform::Bijection(bijection) => {
            visit_child_references(&bijection.forward, anchor, visit);
            visit_child_references(&bijection.inverse, anchor, visit);
        }
        Transform::ByDimension(by_dimension) => {
            for item in &by_dimension.transformations {
                visit_child_references(&item.transformation, &mut None, visit);
            }
        }
        _ => {}
    }
}

fn visit_child_references<'a>(
    child: &'a SubTransform,
    anchor: &mut Option<&'a CoordinateSystemRef>,
    visit: &mut impl FnMut(&'a CoordinateSystemRef, &'a CoordinateSystemRef),
) {
    for reference in child.input.iter().chain(&child.output) {
        visit(reference, anchor.get_or_insert(reference));
    }
    visit_nested_references(&child.transform, anchor, visit);
}

/// An endpoint that a child takes from its context, and the error if it declares a different one.
type InheritedRef<'a> = (Option<&'a CoordinateSystemRef>, &'static str);

/// Validate that references declared by nested transforms agree with those implied by their context.
///
/// `input` and `output` are the endpoints of `transform`, where known.
pub(super) fn validate_nested_references(
    accum: &mut Accumulator,
    transform: &Transform,
    input: Option<&CoordinateSystemRef>,
    output: Option<&CoordinateSystemRef>,
) -> Result<(), DiagnosticError> {
    match transform {
        Transform::Sequence(sequence) => {
            let children = &sequence.transformations;
            let mut child_input = (input, "input does not match sequence input");
            for (i, child) in children.iter().enumerate() {
                let child_output = match children.get(i + 1) {
                    Some(next) => declared_output(child).or_else(|| declared_input(next)),
                    None => output,
                };
                accum.with_keys(&["transformations".into(), i.into()], |a| {
                    // Only the last child's output can mismatch.
                    // Other mismatches are reported on the input of the next child.
                    validate_child_references(
                        a,
                        child,
                        child_input,
                        (child_output, "output does not match sequence output"),
                    )
                })?;
                child_input = (
                    child_output,
                    "input does not match the output of the previous transformation",
                );
            }
        }
        Transform::Bijection(bijection) => {
            accum.with_key("forward", |a| {
                validate_child_references(
                    a,
                    &bijection.forward,
                    (input, "forward input does not match bijection input"),
                    (output, "forward output does not match bijection output"),
                )
            })?;
            accum.with_key("inverse", |a| {
                validate_child_references(
                    a,
                    &bijection.inverse,
                    (output, "inverse input does not match bijection output"),
                    (input, "inverse output does not match bijection input"),
                )
            })?;
        }
        Transform::ByDimension(by_dimension) => {
            // Children act on subsets of axes, so they do not inherit the parent's endpoints.
            for (i, item) in by_dimension.transformations.iter().enumerate() {
                let child = &item.transformation;
                accum.with_keys(
                    &["transformations".into(), i.into(), "transformation".into()],
                    |a| {
                        validate_nested_references(
                            a,
                            &child.transform,
                            child.input.as_ref(),
                            child.output.as_ref(),
                        )
                    },
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_child_references(
    accum: &mut Accumulator,
    child: &SubTransform,
    input: InheritedRef<'_>,
    output: InheritedRef<'_>,
) -> Result<(), DiagnosticError> {
    for (key, declared, (inherited, message)) in [
        ("input", child.input.as_ref(), input),
        ("output", child.output.as_ref(), output),
    ] {
        if let (Some(declared), Some(inherited)) = (declared, inherited)
            && declared != inherited
        {
            accum.diagnose_at(key, Level::Error, message)?;
        }
    }
    validate_nested_references(
        accum,
        &child.transform,
        child.input.as_ref().or(input.0),
        child.output.as_ref().or(output.0),
    )
}

/// The input declared by a transform, or else by the nested transform that is applied first.
fn declared_input(transform: &SubTransform) -> Option<&CoordinateSystemRef> {
    transform
        .input
        .as_ref()
        .or_else(|| match &transform.transform {
            Transform::Sequence(sequence) => {
                sequence.transformations.first().and_then(declared_input)
            }
            Transform::Bijection(bijection) => {
                declared_input(&bijection.forward).or_else(|| declared_output(&bijection.inverse))
            }
            _ => None,
        })
}

/// The output declared by a transform, or else by the nested transform that is applied last.
fn declared_output(transform: &SubTransform) -> Option<&CoordinateSystemRef> {
    transform
        .output
        .as_ref()
        .or_else(|| match &transform.transform {
            Transform::Sequence(sequence) => {
                sequence.transformations.last().and_then(declared_output)
            }
            Transform::Bijection(bijection) => {
                declared_output(&bijection.forward).or_else(|| declared_input(&bijection.inverse))
            }
            _ => None,
        })
}
