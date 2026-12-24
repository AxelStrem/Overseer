//! Reading a formula: the parsers, and where a formula ends.

use std::cell::Cell;
use crate::types::{OverseerError, OverseerValue};
use super::{BinaryOperator, FormulaEvaluator, FormulaExpression, MethodCall, UnaryOperator};
use nom::{
    branch::alt,
    bytes::complete::{tag, take_while1},
    character::complete::{char, multispace0},
    combinator::{map, opt, peek},
    multi::many0,
    sequence::{delimited, pair, preceded, tuple},
    IResult,
};

impl FormulaEvaluator {
    /// Parse a lambda once, for a caller about to apply it to every entry of a list - parsing it
    /// again per entry cost more than evaluating it.
    pub fn parse_lambda(lambda_src: &str) -> Result<FormulaExpression, OverseerError> {
        Self::parse_expression(lambda_src)
            .map_err(|_| OverseerError::FormulaError("invalid formula error".to_string()))
    }

    /// Parse a formula string into a FormulaExpression
    pub(super) fn parse_expression(input: &str) -> Result<FormulaExpression, String> {
        let trimmed = input.trim();
        let _brackets = crate::scoped::put_value(&BRACKETS, 0);
        let _joined = crate::scoped::put_value(&JOINED, 0);
        match expression(trimmed) {
            Ok((remaining, expr)) => {
                if remaining.trim().is_empty() {
                    Ok(expr)
                } else {
                    Err(format!("Unexpected characters: {}", remaining))
                }
            }
            Err(_) => Err("Failed to parse expression".to_string()),
        }
    }
}

thread_local! {
    /// How many expressions the one being read stands inside.
    static BRACKETS: Cell<usize> = const { Cell::new(0) };
    /// How many times the formula being read has made an expression out of another.
    static JOINED: Cell<usize> = const { Cell::new(0) };
}

/// A failure no other way of reading the text is tried after.
fn beyond_limits(input: &str) -> nom::Err<nom::error::Error<&str>> {
    nom::Err::Failure(nom::error::Error::new(input, nom::error::ErrorKind::TooLarge))
}

/// Count `more` expressions made out of others - see `deep::OPERATORS`.
fn joining(input: &str, more: usize) -> Result<(), nom::Err<nom::error::Error<&str>>> {
    let joined = JOINED.get() + more;
    JOINED.set(joined);
    if joined > crate::deep::OPERATORS {
        return Err(beyond_limits(input));
    }
    Ok(())
}

// Parser combinators for formula expressions

/// Parse a complete expression with operator precedence
fn expression(input: &str) -> IResult<&str, FormulaExpression> {
    let inside = BRACKETS.get();
    if inside > crate::deep::BRACKETS_DEEP {
        return Err(beyond_limits(input));
    }
    let _deeper = crate::scoped::put_value(&BRACKETS, inside + 1);
    // Highest level: ternary operator
    crate::deep::with_room(|| ternary_expression(input))
}

/// Ternary operator: condition ? then : else
fn ternary_expression(input: &str) -> IResult<&str, FormulaExpression> {
    // Helper to skip ASCII whitespaces (consistent with multispace0 for our inputs)
    fn skip_ws(s: &str) -> &str {
        let mut i = 0usize;
        for ch in s.chars() {
            if ch.is_whitespace() {
                i += ch.len_utf8();
            } else {
                break;
            }
        }
        &s[i..]
    }

    let (rest, cond) = logical_or_expression(input)?;
    // Try to parse '?' following the condition
    let r1 = skip_ws(rest);
    if let Some(after_q) = r1.strip_prefix('?') {
        joining(r1, 1)?;
        let after_q = skip_ws(after_q);
        if let Some(after_colon) = after_q.strip_prefix(':') {
            // Elvis form: A ?: C  => then = A, else = C
            let after_colon = skip_ws(after_colon);
            let (rest_after, else_e) = crate::deep::with_room(|| ternary_expression(after_colon))?;
            return Ok((
                rest_after,
                FormulaExpression::Conditional {
                    condition: Box::new(cond),
                    then_branch: None,
                    else_branch: Box::new(else_e),
                },
            ));
        } else {
            // Standard ternary: parse then and else branches
            let (after_then, then_e) = crate::deep::with_room(|| ternary_expression(after_q))?;
            let r2 = skip_ws(after_then);
            if !r2.starts_with(':') {
                return Err(nom::Err::Error(nom::error::Error {
                    input: r2,
                    code: nom::error::ErrorKind::Char,
                }));
            }
            let mut after_colon = &r2[1..];
            after_colon = skip_ws(after_colon);
            let (rest_after, else_e) = crate::deep::with_room(|| ternary_expression(after_colon))?;
            return Ok((
                rest_after,
                FormulaExpression::Conditional {
                    condition: Box::new(cond),
                    then_branch: Some(Box::new(then_e)),
                    else_branch: Box::new(else_e),
                },
            ));
        }
    }
    Ok((rest, cond))
}

/// Logical OR (||) with short-circuit semantics at evaluation time
fn logical_or_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, first) = logical_and_expression(input)?;
    let (input, ops) = many0(pair(
        delimited(multispace0, tag("||"), multispace0),
        logical_and_expression,
    ))(input)?;
    joining(input, ops.len())?;
    Ok((
        input,
        ops.into_iter()
            .fold(first, |acc, (_, expr)| FormulaExpression::BinaryOp {
                left: Box::new(acc),
                operator: BinaryOperator::Or,
                right: Box::new(expr),
            }),
    ))
}

/// Logical AND (&&)
fn logical_and_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, first) = comparison_expression(input)?;
    let (input, ops) = many0(pair(
        delimited(multispace0, tag("&&"), multispace0),
        comparison_expression,
    ))(input)?;
    joining(input, ops.len())?;
    Ok((
        input,
        ops.into_iter()
            .fold(first, |acc, (_, expr)| FormulaExpression::BinaryOp {
                left: Box::new(acc),
                operator: BinaryOperator::And,
                right: Box::new(expr),
            }),
    ))
}

/// New: comparison layer (==, !=, <, <=, >, >=) with lower precedence than +,-
fn comparison_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, first) = additive_expression(input)?;
    let (input, ops) = many0(pair(
        delimited(
            multispace0,
            alt((
                tag("=="),
                tag("!="),
                tag("<="),
                tag(">="),
                tag("<"),
                tag(">"),
            )),
            multispace0,
        ),
        additive_expression,
    ))(input)?;
    joining(input, ops.len())?;

    Ok((
        input,
        ops.into_iter().fold(first, |acc, (op, expr)| {
            let operator = match op {
                "==" => BinaryOperator::Equal,
                "!=" => BinaryOperator::NotEqual,
                "<" => BinaryOperator::LessThan,
                "<=" => BinaryOperator::LessThanOrEqual,
                ">" => BinaryOperator::GreaterThan,
                ">=" => BinaryOperator::GreaterThanOrEqual,
                _ => unreachable!(),
            };
            FormulaExpression::BinaryOp {
                left: Box::new(acc),
                operator,
                right: Box::new(expr),
            }
        }),
    ))
}

/// Parse addition and subtraction (lowest precedence)
fn additive_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, first) = multiplicative_expression(input)?;
    let (input, operations) = many0(pair(
        delimited(multispace0, alt((char('+'), char('-'))), multispace0),
        multiplicative_expression,
    ))(input)?;
    joining(input, operations.len())?;

    Ok((
        input,
        operations.into_iter().fold(first, |acc, (op, expr)| {
            let operator = match op {
                '+' => BinaryOperator::Add,
                '-' => BinaryOperator::Subtract,
                _ => unreachable!(),
            };
            FormulaExpression::BinaryOp {
                left: Box::new(acc),
                operator,
                right: Box::new(expr),
            }
        }),
    ))
}

/// Parse multiplication and division (higher precedence)
fn multiplicative_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, first) = unary_expression(input)?;
    let (input, operations) = many0(pair(
        delimited(multispace0, alt((char('*'), char('/'), char('%'))), multispace0),
        unary_expression,
    ))(input)?;
    joining(input, operations.len())?;

    Ok((
        input,
        operations.into_iter().fold(first, |acc, (op, expr)| {
            let operator = match op {
                '*' => BinaryOperator::Multiply,
                '/' => BinaryOperator::Divide,
                '%' => BinaryOperator::Modulo,
                _ => unreachable!(),
            };
            FormulaExpression::BinaryOp {
                left: Box::new(acc),
                operator,
                right: Box::new(expr),
            }
        }),
    ))
}

/// A `-` before a value negates it, unless the value is a number literal, which carries its
/// own sign.
fn negation(input: &str) -> IResult<&str, UnaryOperator> {
    let (rest, _) = delimited(multispace0, char('-'), multispace0)(input)?;
    let (after_space, _) = multispace0(input)?;
    if number(after_space).is_ok() {
        return Err(nom::Err::Error(nom::error::Error::new(input, nom::error::ErrorKind::Not)));
    }
    Ok((rest, UnaryOperator::Negate))
}

/// Parse unary expressions like !expr and -expr
fn unary_expression(input: &str) -> IResult<&str, FormulaExpression> {
    let (input, prefixes) = many0(alt((
        map(delimited(multispace0, char('!'), multispace0), |_| UnaryOperator::Not),
        negation,
    )))(input)?;
    joining(input, prefixes.len())?;
    let (input, mut expr) = primary_expression(input)?;
    // Parse zero or more method calls for chaining
    let (input, calls) = many0(method_call)(input)?;
    if !calls.is_empty() {
        expr = FormulaExpression::MethodChain {
            base: Box::new(expr),
            calls,
        };
    }
    // Optionally parse a parameter suffix like .color AFTER method calls
    let (input, param_opt) = opt(preceded(
        char('.'),
        take_while1(|c: char| c.is_alphanumeric() || c == '_' || c == '-'),
    ))(input)?;
    if let Some(param) = param_opt {
        let param = param.to_string();
        expr = match expr {
            FormulaExpression::FieldReference(name) => FormulaExpression::PathParam {
                path: vec![name],
                param,
            },
            FormulaExpression::PathReference(path) => FormulaExpression::PathParam { path, param },
            other => other,
        };
    }
    // Parse zero or more path tail segments like /child/grand after a method chain or any expr
    let (mut input, tail_segments) = many0(preceded(
        char('/'),
        path_segment,
    ))(input)?;
    let mut followed = !tail_segments.is_empty();
    if followed {
        expr = FormulaExpression::PathFollow {
            base: Box::new(expr),
            segments: tail_segments.into_iter().map(|s| s.to_string()).collect(),
        };
    }
    // What a tail names can be read on, as any list can - `Days.at(day)/meals.count()` - and a
    // further tail after that, left to right.
    while followed {
        let (rest, calls) = many0(method_call)(input)?;
        if calls.is_empty() {
            break;
        }
        joining(rest, 2)?;
        expr = FormulaExpression::MethodChain { base: Box::new(expr), calls };
        let (rest, tail_segments) = many0(preceded(
            char('/'),
            path_segment,
        ))(rest)?;
        input = rest;
        followed = !tail_segments.is_empty();
        if followed {
            expr = FormulaExpression::PathFollow {
                base: Box::new(expr),
                segments: tail_segments.into_iter().map(|s| s.to_string()).collect(),
            };
        }
    }
    // The one written last sits next to the value, so it is applied first.
    for operator in prefixes.into_iter().rev() {
        expr = FormulaExpression::UnaryOp {
            operator,
            expr: Box::new(expr),
        };
    }
    Ok((input, expr))
}

/// Parse primary expressions (numbers, identifiers, function calls, parentheses)
fn primary_expression(input: &str) -> IResult<&str, FormulaExpression> {
    // Parse an atom first
    let (input, atom) = delimited(
        multispace0,
        alt((
            lambda_literal,
            parenthesized_expression,
            function_call,
            string_literal,
            bool_literal,
            current_path_reference,
            relative_path_reference,
            own_path_reference,
            path_reference,
            number,
            field_reference,
        )),
        multispace0,
    )(input)?;
    Ok((input, atom))
}

/// Parse lambda literals: |x| expr or |acc, x| expr
fn lambda_literal(input: &str) -> IResult<&str, FormulaExpression> {
    use nom::multi::separated_list1;
    let (input, _) = char('|')(input)?;
    let (input, params) = separated_list1(
        delimited(multispace0, char(','), multispace0),
        map(
            take_while1(|c: char| c.is_alphanumeric() || c == '_'),
            |s: &str| s.to_string(),
        ),
    )(input)?;
    let (input, _) = char('|')(input)?;
    let (input, body) = expression(input)?;
    Ok((
        input,
        FormulaExpression::Lambda {
            params,
            body: Box::new(body),
        },
    ))
}

/// Parse a method call: .name(args?)
fn method_call(input: &str) -> IResult<&str, MethodCall> {
    use nom::multi::separated_list0;
    let (input, _) = delimited(multispace0, char('.'), multispace0)(input)?;
    let (input, name) = take_while1(|c: char| c.is_alphabetic() || c == '_')(input)?;
    // parse arguments within parentheses (optional content)
    let (input, args_opt) = delimited(
        delimited(multispace0, char('('), multispace0),
        opt(separated_list0(
            delimited(multispace0, char(','), multispace0),
            expression,
        )),
        delimited(multispace0, char(')'), multispace0),
    )(input)?;
    let args = args_opt.unwrap_or_default();
    Ok((
        input,
        MethodCall {
            name: name.to_string(),
            args,
        },
    ))
}

/// Where the formula whose text follows `$(` ends: the index of the `)` that closes it, or None
/// when nothing does. A bracket inside a quoted string is part of the string, and a string runs
/// from `"` to the next `"` not escaped with `\`, as `string_literal` reads it - so what the
/// parser takes for a formula is what the evaluator reads, and `$("a)" + "b")` and
/// `$("\")" + "b")` are one formula each.
pub(crate) fn formula_end(after_open: &str) -> Option<usize> {
    let mut depth = 1;
    brackets(after_open, |i, opens| {
        depth = if opens { depth + 1 } else { depth - 1 };
        (depth == 0).then_some(i)
    })
}

/// Of a formula nothing closes: where what follows each `(` that stays open begins, its own first.
/// A formula begun at one of those has no end either.
pub(crate) fn never_closed(after_open: &str) -> Vec<usize> {
    let mut open = vec![0];
    let _: Option<()> = brackets(after_open, |i, opens| {
        if opens {
            open.push(i + 1);
        } else {
            open.pop();
        }
        None
    });
    open
}

/// Tell `each` of every bracket outside a string, and whether it opens, until it answers.
fn brackets<T>(after_open: &str, mut each: impl FnMut(usize, bool) -> Option<T>) -> Option<T> {
    let mut in_string = false;
    let mut chars = after_open.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' if in_string => {
                chars.next();
            }
            '"' => in_string = !in_string,
            '(' | ')' if !in_string => {
                if let Some(answer) = each(i, c == '(') {
                    return Some(answer);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parse string literals: quoted strings or #HEX-like values used for colors
fn string_literal(input: &str) -> IResult<&str, FormulaExpression> {
    // Quoted string
    // Read as a document's strings are, escapes and all, so `"a\nb"` holds a line break.
    let quoted = |input| {
        let (rest, value) = crate::parser::parse_quoted_string_value(input)?;
        let OverseerValue::String(s) = value else { unreachable!("a quoted string reads as a string") };
        Ok((rest, FormulaExpression::StringLiteral(s)))
    };
    // #hex literal (letters/numbers)
    let hexish = map(
        preceded(char('#'), take_while1(|c: char| c.is_ascii_hexdigit())),
        |s: &str| FormulaExpression::StringLiteral(format!("#{s}")),
    );
    alt((quoted, hexish))(input)
}

/// Parse boolean literals true/false ensuring word boundary (not followed by ident char)
fn bool_literal(input: &str) -> IResult<&str, FormulaExpression> {
    // Match 'true' or 'false'
    let (rest, word) = alt((tag("true"), tag("false")))(input)?;
    // Ensure next char is not an identifier character (avoid consuming prefix of a longer identifier)
    let (_rest2, next) = opt(peek(take_while1(|c: char| c.is_alphanumeric() || c == '_')))(rest)?;
    if next.is_some() {
        // Fail this alternative so other parsers (e.g., field_reference) can match
        return Err(nom::Err::Error(nom::error::Error::new(
            rest,
            nom::error::ErrorKind::Alpha,
        )));
    }
    Ok((rest, FormulaExpression::BooleanLiteral(word == "true")))
}

/// Parse parenthesized expressions
fn parenthesized_expression(input: &str) -> IResult<&str, FormulaExpression> {
    delimited(char('('), expression, char(')'))(input)
}

/// Parse numbers (integers and floats), written as a document's values write them. `inf` and
/// `nan` are numbers only as whole words: `info` is a field.
fn number(input: &str) -> IResult<&str, FormulaExpression> {
    let unsigned = input.strip_prefix('+').unwrap_or(input);
    let (len, _) = crate::numbers::number_at_start(unsigned)
        .ok_or_else(|| nom::Err::Error(nom::error::Error::new(input, nom::error::ErrorKind::Float)))?;
    let (literal, rest) = unsigned.split_at(len);
    match crate::numbers::float_of(literal) {
        Some(n) => Ok((rest, FormulaExpression::Number(n))),
        None => Err(nom::Err::Error(nom::error::Error::new(input, nom::error::ErrorKind::Float))),
    }
}

/// Parse field references (simple identifiers)
fn field_reference(input: &str) -> IResult<&str, FormulaExpression> {
    map(
        take_while1(|c: char| c.is_alphanumeric() || c == '_'),
        |s: &str| FormulaExpression::FieldReference(s.to_string()),
    )(input)
}

/// One step of a path: a name, and which of that name it means when siblings share it -
/// `note#1` is the second `note`, as in an address.
fn path_segment(input: &str) -> IResult<&str, &str> {
    nom::combinator::recognize(pair(
        take_while1(|c: char| c.is_alphanumeric() || c == '_' || c == '-'),
        opt(pair(char('#'), nom::character::complete::digit1)),
    ))(input)
}

/// Parse path references like ../field or ../../field
fn path_reference(input: &str) -> IResult<&str, FormulaExpression> {
    map(
        pair(
            tag(".."),
            many0(preceded(
                char('/'),
                alt((
                    tag(".."),
                    path_segment,
                )),
            )),
        ),
        |(_, parts): (&str, Vec<&str>)| {
            let mut path = vec!["..".to_string()];
            path.extend(parts.into_iter().map(|s| s.to_string()));
            FormulaExpression::PathReference(path)
        },
    )(input)
}

/// Parse paths from the node the formula belongs to, like ./field or ./group/field.
///
/// The node's own, and nothing further up. A bare `field` finds the same thing when it is there,
/// but goes on looking through every ancestor when it is not, and `../field` starts a level too
/// high to say it - so an action on a pressable entry, which runs from the entry itself, had no
/// way to name the entry's own field and be sure of getting nothing else.
fn own_path_reference(input: &str) -> IResult<&str, FormulaExpression> {
    use nom::multi::separated_list1;
    let (input, _) = tag("./")(input)?;
    let (input, segments) = separated_list1(
        char('/'),
        path_segment,
    )(input)?;
    let mut path = vec![".".to_string()];
    path.extend(segments.iter().map(|s| s.to_string()));
    Ok((input, FormulaExpression::PathReference(path)))
}

/// Parse current-node anchored paths like /child or /child/grandchild
fn current_path_reference(input: &str) -> IResult<&str, FormulaExpression> {
    use nom::multi::separated_list1;
    let (input, _) = char('/')(input)?;
    let (input, segments) = separated_list1(
        char('/'),
        path_segment,
    )(input)?;
    if segments.is_empty() {
        return Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::SeparatedList,
        )));
    }
    let mut path = vec!["/".to_string()];
    path.extend(segments.iter().map(|s| s.to_string()));
    Ok((input, FormulaExpression::PathReference(path)))
}

/// Parse identifier-based relative paths like GrandChild/Inner/x (no whitespace around '/')
fn relative_path_reference(input: &str) -> IResult<&str, FormulaExpression> {
    use nom::multi::separated_list1;
    let (input, segments) = separated_list1(
        char('/'),
        path_segment,
    )(input)?;
    // Ensure first segment starts with alpha or underscore to avoid consuming numbers
    if segments.is_empty()
        || !segments[0].chars().next().unwrap_or('0').is_alphabetic()
            && segments[0].chars().next().unwrap_or('_') != '_'
    {
        return Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::Alpha,
        )));
    }
    // Require at least two segments (must contain a slash)
    if segments.len() < 2 {
        return Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::SeparatedList,
        )));
    }
    Ok((
        input,
        FormulaExpression::PathReference(segments.iter().map(|s| s.to_string()).collect()),
    ))
}

/// Parse function calls like today() or days_since(arg1, arg2)
fn function_call(input: &str) -> IResult<&str, FormulaExpression> {
    use nom::multi::separated_list0;
    map(
        tuple((
            take_while1(|c: char| c.is_alphabetic() || c == '_'),
            delimited(
                char('('),
                opt(separated_list0(
                    delimited(multispace0, char(','), multispace0),
                    expression,
                )),
                char(')'),
            ),
        )),
        |(name, args_opt): (&str, Option<Vec<FormulaExpression>>)| {
            FormulaExpression::FunctionCall {
                name: name.to_string(),
                args: args_opt.unwrap_or_default(),
            }
        },
    )(input)
}
