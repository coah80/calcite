use crate::context::{ContextBuilder, ParsedArgument, StringRange};
use crate::error::{BuiltIn, SyntaxError};
use crate::reader::StringReader;
use crate::tree::{Kind, NodeId, ROOT, Tree};

const SEPARATOR: char = ' ';

pub trait Family {
    type Source: Clone;
    type Parser;
    type Value: Clone;
    type Message: From<BuiltIn>;

    fn can_use(source: &Self::Source, node: NodeId, level: u8) -> bool;

    fn parse_argument(
        parser: &Self::Parser,
        reader: &mut StringReader,
        source: &Self::Source,
    ) -> Result<Self::Value, SyntaxError<Self::Message>>;
}

pub type Builder<F> = ContextBuilder<<F as Family>::Source, <F as Family>::Value>;
pub type Error<F> = SyntaxError<<F as Family>::Message>;

pub struct ParseResults<'a, F: Family> {
    pub context: Builder<F>,
    pub reader: StringReader<'a>,
    pub errors: Vec<(NodeId, Error<F>)>,
}

pub fn parse<'a, F: Family>(
    tree: &Tree<F::Parser>,
    reader: StringReader<'a>,
    source: F::Source,
) -> ParseResults<'a, F> {
    let context = ContextBuilder::new(source, ROOT, reader.cursor());
    parse_nodes(tree, ROOT, reader, context)
}

fn parse_child<F: Family>(
    tree: &Tree<F::Parser>,
    child: NodeId,
    reader: &mut StringReader,
    context: &mut Builder<F>,
) -> Result<(), Error<F>> {
    let node = tree.node(child);
    let start = reader.cursor();
    match &node.kind {
        Kind::Root => unreachable!("the root is never a child"),
        Kind::Literal(literal) => {
            if !parse_literal(literal, reader) {
                return Err(SyntaxError::at(
                    BuiltIn::LiteralIncorrect {
                        expected: literal.clone(),
                    },
                    reader,
                ));
            }
        }
        Kind::Argument { name, parser } => {
            let value = F::parse_argument(parser, reader, &context.source)?;
            let range = StringRange::between(start, reader.cursor());
            context.with_argument(name, ParsedArgument { range, value });
        }
    }
    context.with_node(
        child,
        StringRange::between(start, reader.cursor()),
        node.flags.modifier,
        node.flags.fork,
    );
    if reader.can_read() && reader.peek() != Some(SEPARATOR) {
        return Err(SyntaxError::at(BuiltIn::ExpectedArgumentSeparator, reader));
    }
    Ok(())
}

fn parse_literal(literal: &str, reader: &mut StringReader) -> bool {
    let rest = reader.remaining();
    if !rest.starts_with(literal) {
        return false;
    }
    let after = &rest[literal.len()..];
    if after.is_empty() || after.starts_with(SEPARATOR) {
        reader.set_cursor(reader.cursor() + literal.len());
        return true;
    }
    false
}

fn parse_nodes<'a, F: Family>(
    tree: &Tree<F::Parser>,
    node: NodeId,
    original: StringReader<'a>,
    so_far: Builder<F>,
) -> ParseResults<'a, F> {
    let mut errors = Vec::new();
    let mut potentials: Vec<ParseResults<'a, F>> = Vec::new();
    for &child in tree.relevant_nodes(node, &original) {
        let child_node = tree.node(child);
        if !F::can_use(&so_far.source, child, child_node.flags.level) {
            continue;
        }
        let mut context = so_far.copy();
        let mut reader = original;
        if let Err(error) = parse_child::<F>(tree, child, &mut reader, &mut context) {
            errors.push((child, error));
            continue;
        }
        context.command = child_node.flags.executable.then_some(child);
        let needed = if child_node.redirect.is_none() { 2 } else { 1 };
        if !reader.can_read_units(needed) {
            potentials.push(ParseResults {
                context,
                reader,
                errors: Vec::new(),
            });
            continue;
        }
        reader.skip();
        if let Some(redirect) = child_node.redirect {
            let child_context: Builder<F> =
                ContextBuilder::new(so_far.source.clone(), redirect, reader.cursor());
            let parse = parse_nodes::<F>(tree, redirect, reader, child_context);
            context.child = Some(Box::new(parse.context));
            return ParseResults {
                context,
                reader: parse.reader,
                errors: parse.errors,
            };
        }
        potentials.push(parse_nodes::<F>(tree, child, reader, context));
    }
    if potentials.is_empty() {
        return ParseResults {
            context: so_far,
            reader: original,
            errors,
        };
    }
    potentials.sort_by_key(|parse| (parse.reader.can_read(), !parse.errors.is_empty()));
    potentials.swap_remove(0)
}

pub fn parse_error<F: Family>(parse: &ParseResults<F>) -> Option<Error<F>>
where
    F::Message: Clone,
{
    if !parse.reader.can_read() {
        return None;
    }
    if let [(_, error)] = parse.errors.as_slice() {
        return Some(error.clone());
    }
    let error = if parse.context.range.is_empty() {
        BuiltIn::UnknownCommand
    } else {
        BuiltIn::UnknownArgument
    };
    Some(SyntaxError::at(error, &parse.reader))
}
