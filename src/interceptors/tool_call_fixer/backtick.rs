//! Nettoyage des segments entre backticks, préalable à la détection d'un tool
//! call réel (pour ne pas se déclencher sur un format seulement cité en exemple).

/// Retire les segments entre backticks (` `...` ` et ` ```...``` `) du contenu.
///
/// Un vrai tool call peut être précédé d'un préambule textuel (ex: "Je vais
/// naviguer...\n<tool_call>..."), mais les citations markdown d'exemples de
/// tool calls (XML ou `[TOOL_CALLS]`) sont toujours encadrées par des
/// backticks. On les retire avant de tester la présence d'un tool call réel,
/// pour qu'un contenu qui ne fait que *citer* le format ne déclenche pas
/// l'intercepteur.
pub(super) fn strip_backtick_segments(content: &str) -> String {
    // Retire d'abord les blocs à triple backtick, puis les spans à backtick simple.
    let mut stripped = String::with_capacity(content.len());
    let mut chars = content.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '`' {
            // Détecte un triple backtick.
            if chars.peek() == Some(&'`') {
                chars.next();
                if chars.peek() == Some(&'`') {
                    chars.next();
                    // Saute jusqu'au ``` de fermeture.
                    loop {
                        match chars.next() {
                            Some('`') if chars.peek() == Some(&'`') => {
                                chars.next();
                                if chars.peek() == Some(&'`') {
                                    chars.next();
                                    break;
                                }
                            }
                            None => break,
                            _ => {}
                        }
                    }
                    continue;
                }
                // Deux backticks (pas trois) : traité comme du code inline vide.
                continue;
            }
            // Backtick simple : saute jusqu'au backtick de fermeture.
            loop {
                match chars.next() {
                    Some('`') | None => break,
                    _ => {}
                }
            }
            continue;
        }
        stripped.push(c);
    }
    stripped
}
