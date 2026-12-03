//! The parts that a change of a text removed and added (rule
//! A15): a diff by lines, then by words inside a changed line. The opened change of an aemorph
//! shows the text of before with each removed part marked, and the text of after with each added
//! part marked. Pure: no IO, no dependency.
//!
//! The rule: the lines that open and close both texts alike are kept as they are; the lines in
//! between are matched by their longest common subsequence. In each run of lines that do not
//! match, the first removed line pairs with the first added line, the second with the second, and
//! so on; a pair is matched again by its words (runs of white space and of other characters, so
//! that the text comes back whole). A line with no pair is marked whole. A text too long for the
//! table (`TABLE_LIMIT` cells) is marked whole in its changed part, so the rule never takes more
//! than a bounded time and memory.
//!
//! A line keeps its end (`\n`, `\r\n`, or none for a last line with no break), and two lines
//! match only with the same end. So two texts that differ always have a marked part: a break or a
//! return that a change added or removed is marked in the line's end, and the view shows it with
//! a visible mark (`BREAK_MARK`, `RETURN_MARK`) where no other part of its line is marked.

/// The most cells of one matching table: past it, the changed part is marked whole.
pub const TABLE_LIMIT: usize = 1_000_000;
/// What the view shows for a line break that a change added or removed.
pub const BREAK_MARK: char = '↵';
/// What the view shows for a carriage return that a change added or removed.
pub const RETURN_MARK: char = '␍';

/// One part of a line: its text, and whether it is marked (removed on the side of before, added
/// on the side of after).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub marked: bool,
}

/// One line of one side, as its parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    pub runs: Vec<Run>,
    /// The line's end as its parts: `\n`, `\r\n`, or none for a last line with no break.
    pub end: Vec<Run>,
}

impl Line {
    fn whole((text, end): (&str, &str), marked: bool) -> Line {
        let mut line = Line::default();
        push(&mut line.runs, text, marked);
        if !end.is_empty() {
            push(&mut line.end, end, marked);
        }
        line
    }

    /// The line's text, without its end.
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    /// Some part of its text is marked.
    fn text_marked(&self) -> bool {
        self.runs.iter().any(|r| r.marked && !r.text.is_empty())
    }

    /// Some part of it is marked: of its text, or of its end.
    pub fn marked(&self) -> bool {
        self.text_marked() || self.end.iter().any(|r| r.marked && !r.text.is_empty())
    }
}

/// The two sides of a change: the text of before with its removed parts, and the text of after
/// with its added parts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub before: Vec<Line>,
    pub after: Vec<Line>,
}

impl Diff {
    /// The two texts differ.
    pub fn changed(&self) -> bool {
        self.before.iter().chain(&self.after).any(Line::marked)
    }
}

/// One side as one text, its lines joined by a line break, and the byte ranges of its marked
/// parts in that text: what a view draws with its marks. A line's end shows as the break between
/// two lines, never as a return or a final break; a part of the end that the change added or
/// removed shows its visible mark, where no part of the line's text is marked.
pub fn joined(lines: &[Line]) -> (String, Vec<(usize, usize)>) {
    let mut text = String::new();
    let mut marks = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if at > 0 {
            text.push('\n');
        }
        for run in &line.runs {
            let start = text.len();
            text.push_str(&run.text);
            if run.marked && !run.text.is_empty() {
                marks.push((start, text.len()));
            }
        }
        if line.text_marked() {
            continue;
        }
        for c in line
            .end
            .iter()
            .filter(|r| r.marked)
            .flat_map(|r| r.text.chars())
        {
            let start = text.len();
            text.push(if c == '\r' { RETURN_MARK } else { BREAK_MARK });
            marks.push((start, text.len()));
        }
    }
    (text, marks)
}

/// What one step of a match does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Same(usize, usize),
    Removed(usize),
    Added(usize),
}

/// The steps that turn `a` into `b`, by their longest common subsequence; `None` when the table
/// would pass `TABLE_LIMIT`.
fn steps<T: PartialEq>(a: &[T], b: &[T]) -> Option<Vec<Step>> {
    let (n, m) = (a.len(), b.len());
    if (n + 1).saturating_mul(m + 1) > TABLE_LIMIT {
        return None;
    }
    // `table[i][j]`: the length of the longest common subsequence of `a[i..]` and `b[j..]`.
    let width = m + 1;
    let mut table = vec![0u32; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i * width + j] = if a[i] == b[j] {
                table[(i + 1) * width + j + 1] + 1
            } else {
                table[(i + 1) * width + j].max(table[i * width + j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(n + m);
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            out.push(Step::Same(i, j));
            i += 1;
            j += 1;
        } else if j < m && (i == n || table[i * width + j + 1] >= table[(i + 1) * width + j]) {
            out.push(Step::Added(j));
            j += 1;
        } else {
            out.push(Step::Removed(i));
            i += 1;
        }
    }
    Some(out)
}

/// The words of a line: runs of white space and runs of other characters, in order.
fn words(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut space: Option<bool> = None;
    for (at, c) in line.char_indices() {
        let is_space = c.is_whitespace();
        if space.is_some_and(|s| s != is_space) {
            out.push(&line[start..at]);
            start = at;
        }
        space = Some(is_space);
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}

/// Adds `text` to `runs`, in the last run when it has the same mark.
fn push(runs: &mut Vec<Run>, text: &str, marked: bool) {
    match runs.last_mut() {
        Some(last) if last.marked == marked => last.text.push_str(text),
        _ => runs.push(Run {
            text: text.to_string(),
            marked,
        }),
    }
}

/// The parts of `a` and of `b`, matched by their longest common subsequence: the parts that
/// only `a` has are marked on its side, the parts that only `b` has on its side.
fn matched(a: &[&str], b: &[&str]) -> Option<(Vec<Run>, Vec<Run>)> {
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for step in steps(a, b)? {
        match step {
            Step::Same(i, _) => {
                push(&mut left, a[i], false);
                push(&mut right, a[i], false);
            }
            Step::Removed(i) => push(&mut left, a[i], true),
            Step::Added(j) => push(&mut right, b[j], true),
        }
    }
    Some((left, right))
}

/// A removed line and its added pair: their texts matched by their words, their ends by their
/// characters.
fn pair(before: (&str, &str), after: (&str, &str)) -> (Line, Line) {
    let Some((left, right)) = matched(&words(before.0), &words(after.0)) else {
        return (Line::whole(before, true), Line::whole(after, true));
    };
    fn chars(end: &str) -> Vec<&str> {
        end.split_inclusive(|_| true).collect()
    }
    let (left_end, right_end) = matched(&chars(before.1), &chars(after.1)).unwrap_or_default();
    (
        Line {
            runs: left,
            end: left_end,
        },
        Line {
            runs: right,
            end: right_end,
        },
    )
}

/// The lines of `text`, each as its text and its end: `\n`, `\r\n`, or none for a last line with
/// no break.
fn lines(text: &str) -> Vec<(&str, &str)> {
    text.split_inclusive('\n')
        .map(|line| match line.strip_suffix('\n') {
            Some(rest) => match rest.strip_suffix('\r') {
                Some(body) => (body, &line[body.len()..]),
                None => (rest, "\n"),
            },
            None => (line, ""),
        })
        .collect()
}

/// The two sides of the change from `before` to `after`.
pub fn diff(before: &str, after: &str) -> Diff {
    let (a, b) = (lines(before), lines(after));
    let head = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a[head..]
        .iter()
        .rev()
        .zip(b[head..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (middle_a, middle_b) = (&a[head..a.len() - tail], &b[head..b.len() - tail]);
    let mut out = Diff::default();
    for line in &a[..head] {
        out.before.push(Line::whole(*line, false));
        out.after.push(Line::whole(*line, false));
    }
    // The middle: matched lines, and the runs of lines that differ between them.
    let found = steps(middle_a, middle_b).unwrap_or_else(|| {
        let removed = (0..middle_a.len()).map(Step::Removed);
        removed
            .chain((0..middle_b.len()).map(Step::Added))
            .collect()
    });
    type Lines<'t> = Vec<(&'t str, &'t str)>;
    let (mut removed, mut added): (Lines, Lines) = (Vec::new(), Vec::new());
    let flush = |out: &mut Diff, removed: &mut Lines, added: &mut Lines| {
        for k in 0..removed.len().max(added.len()) {
            match (removed.get(k), added.get(k)) {
                (Some(x), Some(y)) => {
                    let (left, right) = pair(*x, *y);
                    out.before.push(left);
                    out.after.push(right);
                }
                (Some(x), None) => out.before.push(Line::whole(*x, true)),
                (None, Some(y)) => out.after.push(Line::whole(*y, true)),
                (None, None) => {}
            }
        }
        removed.clear();
        added.clear();
    };
    for step in found {
        match step {
            Step::Same(i, _) => {
                flush(&mut out, &mut removed, &mut added);
                out.before.push(Line::whole(middle_a[i], false));
                out.after.push(Line::whole(middle_a[i], false));
            }
            Step::Removed(i) => removed.push(middle_a[i]),
            Step::Added(j) => added.push(middle_b[j]),
        }
    }
    flush(&mut out, &mut removed, &mut added);
    for line in &a[a.len() - tail..] {
        out.before.push(Line::whole(*line, false));
        out.after.push(Line::whole(*line, false));
    }
    out
}

#[cfg(test)]
#[path = "diff_tests.rs"]
mod tests;
