use std::ops::RangeInclusive;

/// The input and output dimensionalities permitted by a transform's parameters.
///
/// This describes rank constraints that can be derived without resolving coordinate system
/// references or reading backing arrays.
/// Other transform requirements, such as matrix values, are checked separately.
#[derive(Clone, Debug)]
pub struct TransformDimensions(Option<RankPairs>);

#[derive(Clone, Debug)]
struct RankPairs {
    input: RangeInclusive<usize>,
    output: RangeInclusive<usize>,
    // Linked ranges have equal lengths and pair ranks at the same offset from their starts.
    linked: bool,
}

impl TransformDimensions {
    /// Possible input ranks, or `None` if there is no feasible rank pair.
    pub fn input_range(&self) -> Option<RangeInclusive<usize>> {
        self.0.as_ref().map(|ranks| ranks.input.clone())
    }

    /// Possible output ranks, or `None` if there is no feasible rank pair.
    pub fn output_range(&self) -> Option<RangeInclusive<usize>> {
        self.0.as_ref().map(|ranks| ranks.output.clone())
    }

    /// The input rank if it is uniquely determined.
    pub fn exact_input(&self) -> Option<usize> {
        exact(self.input_range()?)
    }

    /// The output rank if it is uniquely determined.
    pub fn exact_output(&self) -> Option<usize> {
        exact(self.output_range()?)
    }

    /// Whether at least one permitted rank pair matches the supplied endpoints.
    ///
    /// Pass `None` for an endpoint whose rank is unknown.
    pub fn is_compatible(&self, input: Option<usize>, output: Option<usize>) -> bool {
        let Some(ranks) = &self.0 else {
            return false;
        };
        if input.is_some_and(|rank| !ranks.input.contains(&rank))
            || output.is_some_and(|rank| !ranks.output.contains(&rank))
        {
            return false;
        }
        if let (true, Some(input), Some(output)) = (ranks.linked, input, output) {
            return input - ranks.input.start() == output - ranks.output.start();
        }
        true
    }

    pub(super) const IMPOSSIBLE: Self = Self(None);

    pub(super) fn independent(input: RangeInclusive<usize>, output: RangeInclusive<usize>) -> Self {
        if input.is_empty() || output.is_empty() {
            return Self::IMPOSSIBLE;
        }
        Self(Some(RankPairs {
            input,
            output,
            linked: false,
        }))
    }

    pub(super) fn fixed(input: usize, output: usize) -> Self {
        Self::independent(input..=input, output..=output)
    }

    pub(super) fn linked(input_start: usize, output_start: usize) -> Self {
        let width = usize::MAX - input_start.max(output_start);
        Self(Some(RankPairs {
            input: input_start..=input_start + width,
            output: output_start..=output_start + width,
            linked: true,
        }))
    }

    pub(in crate::v0_6) fn is_possible(&self) -> bool {
        self.0.is_some()
    }

    pub(super) fn bind(self, input: Option<usize>, output: Option<usize>) -> Self {
        let mut result = self;
        if let Some(input) = input {
            result = result.restrict_input(input..=input);
        }
        if let Some(output) = output {
            result = result.restrict_output(output..=output);
        }
        result
    }

    pub(super) fn restrict_input(self, bounds: RangeInclusive<usize>) -> Self {
        Self(self.0.and_then(|ranks| ranks.restrict_input(&bounds)))
    }

    pub(super) fn restrict_output(self, bounds: RangeInclusive<usize>) -> Self {
        Self(self.0.and_then(|ranks| ranks.restrict_output(&bounds)))
    }

    pub(super) fn then(self, next: Self) -> Self {
        Self(self.0.zip(next.0).and_then(|(left, right)| {
            let shared = intersect(&left.output, &right.input)?;
            let left = left.restrict_output(&shared)?;
            let right = right.restrict_input(&shared)?;
            Some(RankPairs {
                input: left.input,
                output: right.output,
                linked: left.linked && right.linked,
            })
        }))
    }

    pub(super) fn intersect_preserved_ranks(self, other: Self) -> Self {
        Self(self.0.zip(other.0).and_then(|(left, right)| {
            let shared = intersect(&left.equal_ranks()?, &right.equal_ranks()?)?;
            Some(RankPairs {
                input: shared.clone(),
                output: shared,
                linked: true,
            })
        }))
    }
}

impl RankPairs {
    fn restrict_input(mut self, bounds: &RangeInclusive<usize>) -> Option<Self> {
        let input = intersect(&self.input, bounds)?;
        if self.linked {
            self.output = translate(&input, *self.input.start(), *self.output.start());
        }
        self.input = input;
        Some(self)
    }

    fn restrict_output(mut self, bounds: &RangeInclusive<usize>) -> Option<Self> {
        let output = intersect(&self.output, bounds)?;
        if self.linked {
            self.input = translate(&output, *self.output.start(), *self.input.start());
        }
        self.output = output;
        Some(self)
    }

    fn equal_ranks(&self) -> Option<RangeInclusive<usize>> {
        if self.linked && self.input.start() != self.output.start() {
            return None;
        }
        intersect(&self.input, &self.output)
    }
}

fn exact(range: RangeInclusive<usize>) -> Option<usize> {
    (range.start() == range.end()).then_some(*range.start())
}

fn intersect(
    left: &RangeInclusive<usize>,
    right: &RangeInclusive<usize>,
) -> Option<RangeInclusive<usize>> {
    let start = *left.start().max(right.start());
    let end = *left.end().min(right.end());
    (start <= end).then_some(start..=end)
}

fn translate(
    range: &RangeInclusive<usize>,
    source_start: usize,
    target_start: usize,
) -> RangeInclusive<usize> {
    // The range is a subset of one linked interval, so the offsets fit the other interval.
    let start = target_start + (range.start() - source_start);
    let end = target_start + (range.end() - source_start);
    start..=end
}
