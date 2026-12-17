use calcite_nbt::Tag;
pub use calcite_nbt::text::{Text,compound};

pub fn copy_on_click(text: &str) -> Tag {
    let copied = Text::literal(text)
        .color("green")
        .copy_to_clipboard(text)
        .hover_text(Text::translatable("chat.copy.click", Vec::new()).into_tag())
        .insertion(text)
        .into_tag();
    Text::translatable("chat.square_brackets", vec![copied]).into_tag()
}
