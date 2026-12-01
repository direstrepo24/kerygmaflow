//! Offline Greek (NT) & Hebrew (AT) biblical word lexicon + LogosKLogos interlinear URL builder.
//!
//! Provides instant zero-latency original-language study cards when the preacher clicks any word
//! in an active verse, plus one-click deep-linking to `https://logosklogos.com/{AT|NT}/{Book}/{Ch}/{V}`.

use kf_bible::normalize_spanish;

#[derive(Clone, Debug, PartialEq)]
pub struct OriginalWordEntry {
    pub language: &'static str,
    pub original: &'static str,
    pub transliteration: &'static str,
    pub strong: &'static str,
    pub meaning: &'static str,
}

/// Builds the exact LogosKLogos interlinear URL for any of the 66 canonical Spanish books.
/// Examples:
/// - Mateo 1:1 -> `https://logosklogos.com/NT/Mt/1/1`
/// - Génesis 1:1 -> `https://logosklogos.com/AT/Gn/1/1`
pub fn logosklogos_url(book_name: &str, chapter: u16, verse: u16) -> String {
    let norm = normalize_spanish(book_name);
    let (testament, abbr) = match norm.as_str() {
        // Antiguo Testamento (AT)
        "genesis" => ("AT", "Gn"),
        "exodo" => ("AT", "Ex"),
        "levitico" => ("AT", "Lv"),
        "numeros" => ("AT", "Nm"),
        "deuteronomio" => ("AT", "Dt"),
        "josue" => ("AT", "Jos"),
        "jueces" => ("AT", "Jue"),
        "rut" => ("AT", "Rt"),
        "1 samuel" => ("AT", "1S"),
        "2 samuel" => ("AT", "2S"),
        "1 reyes" => ("AT", "1R"),
        "2 reyes" => ("AT", "2R"),
        "1 cronicas" => ("AT", "1Cr"),
        "2 cronicas" => ("AT", "2Cr"),
        "esdras" => ("AT", "Esd"),
        "nehemias" => ("AT", "Neh"),
        "ester" => ("AT", "Est"),
        "job" => ("AT", "Job"),
        "salmos" | "salmo" => ("AT", "Sal"),
        "proverbios" => ("AT", "Pr"),
        "eclesiastes" => ("AT", "Ec"),
        "cantares" => ("AT", "Cnt"),
        "isaias" => ("AT", "Is"),
        "jeremias" => ("AT", "Jer"),
        "lamentaciones" => ("AT", "Lm"),
        "ezequiel" => ("AT", "Ez"),
        "daniel" => ("AT", "Dn"),
        "oseas" => ("AT", "Os"),
        "joel" => ("AT", "Jl"),
        "amos" => ("AT", "Am"),
        "abdias" => ("AT", "Abd"),
        "jonas" => ("AT", "Jon"),
        "miqueas" => ("AT", "Mi"),
        "nahum" => ("AT", "Nah"),
        "habacuc" => ("AT", "Hab"),
        "sofonias" => ("AT", "Sof"),
        "hageo" => ("AT", "Hag"),
        "zacarias" => ("AT", "Zac"),
        "malaquias" => ("AT", "Mal"),
        // Nuevo Testamento (NT)
        "mateo" => ("NT", "Mt"),
        "marcos" => ("NT", "Mr"),
        "lucas" => ("NT", "Lc"),
        "juan" => ("NT", "Jn"),
        "hechos" => ("NT", "Hch"),
        "romanos" => ("NT", "Ro"),
        "1 corintios" => ("NT", "1Co"),
        "2 corintios" => ("NT", "2Co"),
        "galatas" => ("NT", "Ga"),
        "efesios" => ("NT", "Ef"),
        "filipenses" => ("NT", "Fil"),
        "colosenses" => ("NT", "Col"),
        "1 tesalonicenses" => ("NT", "1Ts"),
        "2 tesalonicenses" => ("NT", "2Ts"),
        "1 timoteo" => ("NT", "1Ti"),
        "2 timoteo" => ("NT", "2Ti"),
        "tito" => ("NT", "Tit"),
        "filemon" => ("NT", "Flm"),
        "hebreos" => ("NT", "Heb"),
        "santiago" => ("NT", "Stg"),
        "1 pedro" => ("NT", "1P"),
        "2 pedro" => ("NT", "2P"),
        "1 juan" => ("NT", "1Jn"),
        "2 juan" => ("NT", "2Jn"),
        "3 juan" => ("NT", "3Jn"),
        "judas" => ("NT", "Jud"),
        "apocalipsis" => ("NT", "Ap"),
        _ => ("NT", "Mt"),
    };
    format!("https://logosklogos.com/{testament}/{abbr}/{chapter}/{verse}")
}

pub fn is_old_testament(book_name: &str) -> bool {
    logosklogos_url(book_name, 1, 1).contains("/AT/")
}

/// Looks up an offline Greek (NT) or Hebrew (AT) theological lexicon entry for a clicked Spanish word.
pub fn lookup_original_word(word: &str, book_name: &str) -> Option<OriginalWordEntry> {
    let w = normalize_spanish(word);
    let is_at = is_old_testament(book_name);

    let entry = match (is_at, w.as_str()) {
        // --- High-frequency theological roots (AT Hebrew vs NT Greek) ---
        (true, "dios") => ("Hebreo", "אֱלֹהִים", "Elohim", "H430", "Dios creador, plural de majestad y plenitud de poder."),
        (false, "dios") => ("Griego", "θεός", "Theós", "G2316", "Dios supremo, Creador y Padre."),
        (true, "jehova" | "senor") => ("Hebreo", "יְהוָה", "YHWH (Yahweh)", "H3068", "El Eterno, el que ES por sí mismo; nombre de pacto de Dios."),
        (false, "senor") => ("Griego", "κύριος", "Kýrios", "G2962", "Señor, dueño soberano con autoridad suprema."),
        (false, "cristo") => ("Griego", "Χριστός", "Christós", "G5547", "El Ungido, el Mesías prometido (equiv. hebreo Mashíaj)."),
        (false, "jesus") => ("Griego", "Ἰησοῦς", "Iēsoús", "G2424", "Jehová salva (del hebreo Yeshúa)."),
        (true, "espiritu") => ("Hebreo", "רוּחַ", "Rúaj", "H7307", "Espíritu, aliento vital, viento de Dios que da vida."),
        (false, "espiritu") => ("Griego", "πνεῦμα", "Pneûma", "G4151", "Espíritu, soplo divino; parte espiritual del ser humano."),
        (true, "alma") => ("Hebreo", "נֶפֶשׁ", "Néfesh", "H5315", "Alma, ser viviente, apetito, vida interior."),
        (false, "alma") => ("Griego", "ψυχή", "Psychḗ", "G5590", "Alma: mente, voluntad y emociones del ser humano."),
        (false, "cuerpo") => ("Griego", "σῶμα", "Sōma", "G4983", "Cuerpo físico u organismo vivo; también el Cuerpo de Cristo."),
        (true, "palabra") => ("Hebreo", "דָּבָר", "Dabár", "H1697", "Palabra, asunto, hecho hablado con poder creador."),
        (false, "palabra" | "verbo") => ("Griego", "λόγος / ῥῆμα", "Lógos / Rhēma", "G3056 / G4487", "Lógos: Palabra eterna/razón divina; Rhēma: palabra hablada/revelada."),
        (false, "fe" | "cree" | "creemos" | "creyo") => ("Griego", "πίστις", "Pístis", "G4102", "Fe, convicción firme, confianza plena y fidelidad en Dios."),
        (true, "fe" | "creyo") => ("Hebreo", "אֱמוּנָה", "Emunáh", "H530", "Firmeza, fidelidad constante, apoyo seguro en Dios."),
        (false, "certeza" | "sustancia") => ("Griego", "ὑπόστασις", "Hypóstasis", "G5287", "Sustancia real, título de propiedad, fundamento sólido bajo algo."),
        (false, "conviccion") => ("Griego", "ἔλεγχος", "Élenchos", "G1650", "Prueba convincente, evidencia demostrada de lo invisible."),
        (false, "amor" | "amo" | "aman") => ("Griego", "ἀγάπη", "Agápē", "G26", "Amor incondicional, sacrificial y deliberado que viene de Dios."),
        (true, "amor" | "misericordia") => ("Hebreo", "חֶסֶד", "Jésed", "H2617", "Amor leal de pacto, misericordia fiel que nunca falla."),
        (false, "gracia") => ("Griego", "χάρις", "Cháris", "G5485", "Favor inmerecido y poder capacitador de Dios en el creyente."),
        (false, "poder") => ("Griego", "δύναμις", "Dýnamis", "G1411", "Poder inherente, capacidad milagrosa y fuerza activa."),
        (false, "fuerza" | "fortaleceos" | "fortalece") => ("Griego", "ἰσχύς / κράτος", "Ischýs / Krátos", "G2479 / G2904", "Ischýs: vigor/fuerza poseída; Krátos: dominio ejercido con poder."),
        (false, "viva" | "vida") => ("Griego", "ζωή / ζάω", "Zōḗ / Záō", "G2222 / G2198", "Vida espiritual plena y eterna que fluye de Dios."),
        (false, "eficaz") => ("Griego", "ἐνεργής", "Energḗs", "G1756", "Activa, operante, llena de energía efectiva que produce resultados."),
        (false, "verdad") => ("Griego", "ἀλήθεια", "Alḗtheia", "G225", "Verdad descubierta, realidad divina sin ocultamiento."),
        (true, "verdad") => ("Hebreo", "אֱמֶת", "Emet", "H571", "Verdad firme, confiabilidad absoluta e inmutable."),
        (true, "paz") => ("Hebreo", "שָׁלוֹם", "Shalóm", "H7965", "Paz integral, plenitud, bienestar y restauración completa."),
        (false, "paz") => ("Griego", "εἰρήνη", "Eirḗnē", "G1515", "Paz, armonía y reposo en reconciliación con Dios."),
        (true, "pastor") => ("Hebreo", "רָעָה", "Ra'áh", "H7462", "El que apacienta, guía, protege y cuida el rebaño."),
        (false, "pastor") => ("Griego", "ποιμήν", "Poimḗn", "G4166", "Pastor que cuida, alimenta y defiende a las ovejas."),
        (false, "victoria" | "vence" | "vencido") => ("Griego", "νίκη / νικάω", "Níkē / Nikáō", "G3529 / G3528", "Victoria definitiva, vencer y prevalecer en Cristo."),
        (false, "mente" | "pensamiento" | "pensamientos") => ("Griego", "νοῦς / νόημα", "Noûs / Nóēma", "G3563 / G3540", "Mente, facultad de discernimiento espiritual y pensamientos."),
        (false, "corazon") => ("Griego", "καρδία", "Kardía", "G2588", "Centro de la vida interior: voluntad, afectos y conciencia."),
        (true, "corazon") => ("Hebreo", "לֵב", "Lev", "H3820", "Corazón, centro de las decisiones, intelecto y voluntad."),
        (false, "justicia" | "justo") => ("Griego", "δικαιοσύνη", "Dikaiosýnē", "G1343", "Justicia declarada por Dios, rectitud en Cristo."),
        (true, "justicia" | "justo") => ("Hebreo", "צְדָקָה", "Tzedakáh", "H6666", "Rectitud, fidelidad a la norma justa de Dios."),
        (true, "principio") => ("Hebreo", "בְּרֵאשִׁית", "Bereshít", "H7225", "En el principio absoluto, comienzo de la creación."),
        (false, "principio") => ("Griego", "ἀρχή", "Archḗ", "G746", "Principio, origen soberano, autoridad primordial."),
        (false, "mundo") => ("Griego", "κόσμος", "Kósmos", "G2889", "El mundo ordenado, la humanidad o el sistema terrenal."),
        (false, "gloria") => ("Griego", "δόξα", "Dóxa", "G1391", "Esplendor manifiesto, majestad y honor de Dios."),
        (true, "gloria") => ("Hebreo", "כָּבוֹד", "Kabód", "H3519", "Peso de majestad, presencia gloriosa y pesada de Dios."),
        (false, "armadura" | "armas") => ("Griego", "πανοπλία / ὅπλον", "Panoplía / Hóplon", "G3833 / G3696", "Armadura completa de Dios; instrumentos espirituales de guerra."),
        (false, "lucha") => ("Griego", "πάλη", "Pálē", "G3823", "Lucha cuerpo a cuerpo; combate espiritual cercano."),
        (false, "santifique") => ("Griego", "ἁγιάζω", "Hagiázō", "G37", "Apartar completamente para Dios, consagrar y purificar."),
        (false, "obediencia" | "obedecio") => ("Griego", "ὑπακοή", "Hypakoḗ", "G5218", "Escuchar atentamente poniéndose bajo autoridad (obedecer)."),
        (false, "luz") => ("Griego", "φῶς", "Phōs", "G5457", "Luz reveladora que disipa las tinieblas."),
        (true, "luz" | "lampara") => ("Hebreo", "אוֹר / נֵר", "Or / Ner", "H216 / H5216", "Luz divina; lámpara que ilumina el paso siguiente."),
        (false, "espera" | "esperanza") => ("Griego", "ἐλπίς", "Elpís", "G1680", "Esperanza segura y confiada basada en las promesas de Dios."),
        (false, "hijo" | "hijos") => ("Griego", "υἱός", "Huiós", "G5207", "Hijo con plena dignidad, herencia y semejanza del Padre."),
        (false, "padre") => ("Griego", "πατήρ", "Patḗr", "G3962", "Padre celestial, origen y sustentador amoroso."),
        (false, "salvacion" | "salva" | "salvo") => ("Griego", "σωτηρία", "Sōtēría", "G4991", "Salvación integral: rescate, sanidad y preservación eterna."),
        (false, "pecado" | "pecados") => ("Griego", "ἁμαρτία", "Hamartía", "G266", "Errar el blanco; desviación de la voluntad y santidad de Dios."),
        (false, "sangre") => ("Griego", "αἷμα", "Haîma", "G129", "Sangre del pacto y redención derramada por Cristo."),
        (false, "cruz") => ("Griego", "σταυρός", "Staurós", "G4716", "La cruz de Cristo: lugar del sacrificio y triunfo sobre las potestades."),
        (false, "iglesia") => ("Griego", "ἐκκλησία", "Ekklēsía", "G1577", "Asamblea de los llamados afuera; el pueblo reunido de Cristo."),
        (false, "reino") => ("Griego", "βασιλεία", "Basileía", "G932", "Reinado soberano y gobierno activo de Dios."),
        (false, "evangelio") => ("Griego", "εὐαγγέλιον", "Euangélion", "G2098", "Buena noticia de victoria y salvación en Cristo."),
        (false, "gozo" | "alegria") => ("Griego", "χαρά", "Chará", "G5479", "Gozo profundo que nace de la gracia y presencia de Dios."),
        (false, "sabiduria") => ("Griego", "σοφία", "Sophía", "G4678", "Sabiduría divina aplicada a la vida y al discernimiento."),
        (false, "conocimiento") => ("Griego", "ἐπίγνωσις / γνῶσις", "Epígnōsis / Gnōsis", "G1922 / G1108", "Conocimiento pleno, relacional y experiencial de Dios."),
        (false, "eterna" | "eterno") => ("Griego", "αἰώνιος", "Aiṓnios", "G166", "Eterno, perteneciente a la edad venidera y calidad de vida divina."),
        (false, "santo" | "santos") => ("Griego", "ἅγιος", "Hágios", "G40", "Santo, apartado enteramente para Dios."),
        (false, "oracion" | "orando" | "orar") => ("Griego", "προσευχή", "Proseuchḗ", "G4335", "Oración en comunión cara a cara con Dios."),
        (false, "camino") => ("Griego", "ὁδός", "Hodós", "G3598", "Camino, senda de vida; Cristo mismo como único camino al Padre."),
        (false, "espada") => ("Griego", "μάχαιρα", "Máchaira", "G3162", "Espada corta de combate cercano; la Palabra hablada (Rhēma)."),
        (false, "escudo") => ("Griego", "θυρεός", "Thyreós", "G2375", "Escudo grande tipo puerta que cubre todo el cuerpo (la fe)."),
        (false, "diablo" | "maligno") => ("Griego", "διάβολος", "Diábolos", "G1228", "Acusador, calumniador, el que divide con engaño."),
        (false, "cielo" | "cielos" | "celestiales") => ("Griego", "οὐρανός", "Ouranós", "G3772", "Los cielos, esfera espiritual donde reina Cristo."),
        (true, "cielo" | "cielos") => ("Hebreo", "שָׁמַיִם", "Shamáim", "H8064", "Los cielos, expansión creada y morada de Dios."),
        (true, "tierra") => ("Hebreo", "אֶרֶץ", "Éretz", "H776", "La tierra, el mundo creado o la tierra prometida."),
        (false, "tierra") => ("Griego", "γῆ", "Gē", "G1093", "La tierra, el suelo habitable."),
        (false, "unigenito") => ("Griego", "μονογενής", "Monogenḗs", "G3439", "Único en su género, unigénito incomparable del Padre."),
        (false, "muerte" | "muertos") => ("Griego", "θάνατος", "Thánatos", "G2288", "Muerte física o separación espiritual, vencida por Cristo."),
        (false, "fortalezas") => ("Griego", "ὀχύρωμα", "Ochýrōma", "G3794", "Fortaleza militar o argumento mental atrincherado contra la verdad."),
        _ => return None,
    };

    Some(OriginalWordEntry {
        language: entry.0,
        original: entry.1,
        transliteration: entry.2,
        strong: entry.3,
        meaning: entry.4,
    })
}
