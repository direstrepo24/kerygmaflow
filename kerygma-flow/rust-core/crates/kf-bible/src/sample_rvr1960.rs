//! Compiles a 30-verse RVR1960 test dataset into a `.kfb` binary with pericopes & CSR cross-refs.

use std::path::Path;

use crate::builder::{BibleBuilder, RawBook, RawCrossRef, RawPericope, RawVerse};
use crate::error::BibleError;

/// Generates a 30-verse RVR1960 `.kfb` binary file for testing and Slice 0/1 verification.
pub fn build_sample_rvr1960_kfb(output_path: impl AsRef<Path>) -> Result<(), BibleError> {
    let mut b = BibleBuilder::new("RVR1960");

    // Books included in the 30-verse sample corpus.
    let books = [
        (1, "Génesis", "genesis"),
        (19, "Salmos", "salmos"),
        (23, "Isaías", "isaias"),
        (43, "Juan", "juan"),
        (45, "Romanos", "romanos"),
        (46, "1 Corintios", "1-corintios"),
        (49, "Efesios", "efesios"),
        (50, "Filipenses", "filipenses"),
        (62, "1 Juan", "1-juan"),
        (66, "Apocalipsis", "apocalipsis"),
    ];
    for (id, name, key) in books {
        b = b.add_book(RawBook {
            id,
            name: name.to_string(),
            canonical_key: key.to_string(),
        });
    }

    // 30 authentic RVR1960 verses grouped into pericopes.
    let verses: &[(u8, u16, u16, u32, &str)] = &[
        // Pericope 1: La creación (Génesis 1:1-3) [3]
        (1, 1, 1, 1, "En el principio creó Dios los cielos y la tierra."),
        (1, 1, 2, 1, "Y la tierra estaba desordenada y vacía, y las tinieblas estaban sobre la faz del abismo, y el Espíritu de Dios se movía sobre la faz de las aguas."),
        (1, 1, 3, 1, "Y dijo Dios: Sea la luz; y fue la luz."),
        // Pericope 2: Jehová es mi pastor (Salmos 23:1-6) [6 -> 9]
        (19, 23, 1, 2, "Jehová es mi pastor; nada me faltará."),
        (19, 23, 2, 2, "En lugares de delicados pastos me hará descansar; junto a aguas de reposo me pastoreará."),
        (19, 23, 3, 2, "Confortará mi alma; me guiará por sendas de justicia por amor de su nombre."),
        (19, 23, 4, 2, "Aunque ande en valle de sombra de muerte, no temeré mal alguno, porque tú estarás conmigo; tu vara y tu cayado me infundirán aliento."),
        (19, 23, 5, 2, "Aderezas mesa delante de mí en presencia de mis angustiadores; unges mi cabeza con aceite; mi copa está rebosando."),
        (19, 23, 6, 2, "Ciertamente el bien y la misericordia me seguirán todos los días de mi vida, y en la casa de Jehová moraré por largos días."),
        // Pericope 3: Fortaleza en Dios (Isaías 41:10) [1 -> 10]
        (23, 41, 10, 3, "No temas, porque yo estoy contigo; no desmayes, porque yo soy tu Dios que te esfuerzo; siempre te ayudaré, siempre te sustentaré con la diestra de mi justicia."),
        // Pericope 4: De tal manera amó Dios al mundo (Juan 3:16-17) [2 -> 12]
        (43, 3, 16, 4, "Porque de tal manera amó Dios al mundo, que ha dado a su Hijo unigénito, para que todo aquel que en él cree, no se pierda, mas tenga vida eterna."),
        (43, 3, 17, 4, "Porque no envió Dios a su Hijo al mundo para condenar al mundo, sino para que el mundo sea salvo por él."),
        // Pericope 5: Más que vencedores / propósito eterno (Romanos 8:28-30) [3 -> 15]
        (45, 8, 28, 5, "Y sabemos que a los que aman a Dios, todas las cosas les ayudan a bien, esto es, a los que conforme a su propósito son llamados."),
        (45, 8, 29, 5, "Porque a los que antes conoció, también los predestinó para que fuesen hechos conformes a la imagen de su Hijo, para que él sea el primogénito entre muchos hermanos."),
        (45, 8, 30, 5, "Y a los que predestinó, a éstos también llamó; y a los que llamó, a éstos también justificó; y a los que justificó, a éstos también glorificó."),
        // Pericope 6: La preeminencia del amor (1 Corintios 13:4-7) [4 -> 19]
        (46, 13, 4, 6, "El amor es sufrido, es benigno; el amor no tiene envidia, el amor no es jactancioso, no se envanece;"),
        (46, 13, 5, 6, "no hace nada indebido, no busca lo suyo, no se irrita, no guarda rencor;"),
        (46, 13, 6, 6, "no se goza de la injusticia, mas se goza de la verdad."),
        (46, 13, 7, 6, "Todo lo sufre, todo lo cree, todo lo espera, todo lo soporta."),
        // Pericope 7: Cristo sobre todo principado (Efesios 1:20-23) [4 -> 23]
        (49, 1, 20, 7, "la cual operó en Cristo, resucitándole de los muertos y sentándole a su diestra en los lugares celestiales,"),
        (49, 1, 21, 7, "sobre todo principado y autoridad y poder y señorío, y sobre todo nombre que se nombra, no sólo en este siglo, sino también en el venidero;"),
        (49, 1, 22, 7, "y sometió todas las cosas bajo sus pies, y lo dio por cabeza sobre todas las cosas a la iglesia,"),
        (49, 1, 23, 7, "la cual es su cuerpo, la plenitud de Aquel que todo lo llena en todo."),
        // Pericope 8: Paz que sobrepasa todo entendimiento (Filipenses 4:6-7, 13) [3 -> 26]
        (50, 4, 6, 8, "Por nada estéis afanosos, sino sean conocidas vuestras peticiones delante de Dios en toda oración y ruego, con acción de gracias."),
        (50, 4, 7, 8, "Y la paz de Dios, que sobrepasa todo entendimiento, guardará vuestros corazones y vuestros pensamientos en Cristo Jesús."),
        (50, 4, 13, 8, "Todo lo puedo en Cristo que me fortalece."),
        // Pericope 9: Hijos de Dios (1 Juan 3:7-9) [3 -> 29]
        (62, 3, 7, 9, "Hijitos, nadie os engañe; el que hace justicia es justo, como él es justo."),
        (62, 3, 8, 9, "El que practica el pecado es del diablo; porque el diablo peca desde el principio. Para esto apareció el Hijo de Dios, para deshacer las obras del diablo."),
        (62, 3, 9, 9, "Todo aquel que es nacido de Dios, no practica el pecado, porque la simiente de Dios permanece en él; y no puede pecar, porque es nacido de Dios."),
        // Pericope 10: Cielo nuevo y tierra nueva (Apocalipsis 21:4) [1 -> 30]
        (66, 21, 4, 10, "Enjugará Dios toda lágrima de los ojos de ellos; y ya no habrá muerte, ni habrá más llanto, ni clamor, ni dolor; porque las primeras cosas pasaron."),
    ];

    for &(book_id, chapter, verse, pericope_id, text) in verses {
        b = b.add_verse(RawVerse {
            book_id,
            chapter,
            verse,
            pericope_id,
            text: text.to_string(),
        });
    }

    let pericopes = [
        (1, "La creación", (1, 1, 1), (1, 1, 3)),
        (2, "Jehová es mi pastor", (19, 23, 1), (19, 23, 6)),
        (3, "Fortaleza en Dios", (23, 41, 10), (23, 41, 10)),
        (4, "De tal manera amó Dios al mundo", (43, 3, 16), (43, 3, 17)),
        (5, "Más que vencedores", (45, 8, 28), (45, 8, 30)),
        (6, "La preeminencia del amor", (46, 13, 4), (46, 13, 7)),
        (7, "Cristo cabeza de la iglesia", (49, 1, 20), (49, 1, 23)),
        (8, "Paz y fortaleza en Cristo", (50, 4, 6), (50, 4, 13)),
        (9, "Hijos de Dios", (62, 3, 7), (62, 3, 9)),
        (10, "Cielo nuevo y tierra nueva", (66, 21, 4), (66, 21, 4)),
    ];
    for (id, title, (sb, sc, sv), (eb, ec, ev)) in pericopes {
        b = b.add_pericope(RawPericope {
            id,
            title: title.to_string(),
            start_book_id: sb,
            start_chapter: sc,
            start_verse: sv,
            end_book_id: eb,
            end_chapter: ec,
            end_verse: ev,
        });
    }

    // Curated CSR cross-references for preaching navigation.
    let cross_refs = [
        ((19, 23, 4), (23, 41, 10)),
        ((23, 41, 10), (50, 4, 13)),
        ((43, 3, 16), (45, 8, 28)),
        ((43, 3, 16), (62, 3, 8)),
        ((49, 1, 22), (49, 1, 23)),
        ((50, 4, 7), (19, 23, 2)),
    ];
    for (from, to) in cross_refs {
        b = b.add_cross_ref(RawCrossRef { from, to });
    }

    b.write_to_file(output_path)
}

#[cfg(test)]
mod tests {
    use tempfile::NamedTempFile;

    use super::*;
    use crate::parser::parse_spanish_reference;
    use crate::store::BibleStore;

    #[test]
    fn compiles_30_verses_and_queries_zero_copy_mmap_fst_csr() {
        let tmp = NamedTempFile::new().unwrap();
        build_sample_rvr1960_kfb(tmp.path()).unwrap();

        let store = BibleStore::open(tmp.path()).unwrap();
        assert_eq!(store.translation(), "RVR1960");
        assert_eq!(store.verse_count(), 30);

        // 1. Resolve spoken Spanish range -> O(1) contiguous slice
        let parsed =
            parse_spanish_reference("Efesios uno del veintidós al veintitrés").unwrap();
        let (s, e) = store.resolve_reference(&parsed).unwrap();
        let slice = store.passage_slice(s, e).unwrap();
        assert_eq!(slice.len(), 2);
        assert!(slice[0].text.contains("sometió todas las cosas"));
        assert!(slice[1].text.contains("plenitud de Aquel"));

        // 2. Resolve "primera de Juan tres siete"
        let parsed_1jn = parse_spanish_reference("primera de Juan tres siete").unwrap();
        let (j_s, j_e) = store.resolve_reference(&parsed_1jn).unwrap();
        assert_eq!(j_s, j_e);
        assert!(store.verse(j_s).unwrap().text.contains("Hijitos, nadie os engañe"));

        // 3. FST lexical exact & prefix search
        let pastor_hits = store.search_term("pastor");
        assert_eq!(pastor_hits.len(), 1);
        assert!(store.verse(pastor_hits[0]).unwrap().text.contains("Jehová es mi pastor"));

        let prefix_hits = store.search_prefix("fortal", 5);
        assert!(prefix_hits.iter().any(|(term, _)| term == "fortalece"));

        // 4. CSR cross-reference graph & pericope lookup
        let ps23_4 = store.find_verse_id(19, 23, 4).unwrap();
        let xrefs = store.cross_references(ps23_4);
        let isa41_10 = store.find_verse_id(23, 41, 10).unwrap();
        assert_eq!(xrefs, vec![isa41_10]);

        let pericope = store.pericope(7).unwrap();
        assert_eq!(pericope.title.as_str(), "Cristo cabeza de la iglesia");
        assert_eq!(
            store
                .passage_slice(
                    pericope.start_verse_id.to_native(),
                    pericope.end_verse_id.to_native()
                )
                .unwrap()
                .len(),
            4
        );
    }
}
