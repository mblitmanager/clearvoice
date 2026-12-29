//! Offline French accent restoration for transcripts, notes and assistant replies.
//!
//! Deterministic and dependency-free: restores missing diacritics
//! (`e` -> `é/è/ê`, `a` -> `à`, `c` -> `ç`, ...), elisions (`l equipe` -> `l'équipe`)
//! and common past-participle endings (`j'ai mange` -> `j'ai mangé`). Lines that do
//! not look French are returned unchanged so English transcripts stay intact.

include!("accents_lex_a.rs");
include!("accents_lex_b.rs");

const SUBJECT_PRONOUNS: &[&str] = &[
    "je", "tu", "il", "elle", "on", "nous", "vous", "ils", "elles", "qui", "ca", "ça", "cela",
    "celui", "celle", "ceux", "celles", "chacun", "chacune", "personne", "rien", "ne", "n", "y",
    "j",
];

const DETERMINERS: &[&str] = &[
    "le", "la", "les", "un", "une", "du", "au", "aux", "ce", "cet", "cette", "ces", "son", "sa",
    "ses", "mon", "ma", "mes", "ton", "ta", "tes", "notre", "nos", "votre", "vos", "leur",
    "leurs", "aucun", "aucune", "chaque", "plusieurs", "quel", "quelle", "quels", "quelles",
];

const AVOIR_AUX: &[&str] = &[
    "ai", "as", "a", "avons", "avez", "ont", "avais", "avait", "avions", "aviez", "avaient",
    "aurai", "auras", "aura", "aurons", "aurez", "auront", "aurais", "aurait", "aurions",
    "auriez", "auraient", "eus", "eut", "eumes", "eutes", "eurent",
];

const ELIDABLE: &[&str] = &[
    "l", "d", "j", "c", "n", "s", "m", "qu", "jusqu", "lorsqu", "puisqu", "quoiqu",
];

const OU_NEXT: &[&str] = &[
    "est", "es", "etes", "etait", "etaient", "sommes", "sont", "as", "avez", "a", "ont", "vas",
    "va", "allez", "vont", "habite", "habites", "travaille", "travaillez", "se", "trouve",
    "trouvent", "commence", "commencez", "finit", "finissez", "aller", "passer", "mettre",
    "prendre", "peut", "peuvent", "pouvons", "pouvez", "doit", "doivent", "devons", "devez",
    "faut", "sera", "seront", "serait", "etre", "avoir", "faire", "dire", "savoir", "voir",
];

const OU_LOCATION_PREV: &[&str] = &[
    "jour", "jours", "fois", "moment", "moments", "annee", "epoque", "instant", "nuit", "soir",
    "matin", "date", "heure", "endroit", "lieu", "pays", "ville", "region", "salle", "bureau",
];

const SURE_PREV: &[&str] = &[
    "suis", "es", "est", "sommes", "etes", "sont", "etait", "etaient", "sera", "serait", "sois",
    "soit", "etre", "bien", "plus", "moins", "pas", "peu", "assez", "tout", "vraiment",
    "totalement", "parfaitement", "absolument",
];

const DES_NEXT: &[&str] = &[
    "que", "qu", "lors", "maintenant", "demain", "aujourd", "hier", "le", "la", "les", "son",
    "sa", "ses", "leur", "leurs", "notre", "votre", "ce", "cette", "cet", "ces", "matin", "soir",
    "midi", "lorsque", "lorsqu",
];

const LA_HYPHEN_PREV: &[&str] = &[
    "jusque", "de", "au", "par", "celui", "celle", "ceux", "celles", "voici", "voila",
];

const LA_HYPHEN_NEXT: &[&str] = &["bas", "haut", "dedans", "dessus", "dessous"];

/// Past participles whose stem vowel changes (kept explicit to stay accurate).
const PARTICIPLE_FIX: &[(&str, &str)] = &[
    ("protège", "protégé"),
    ("espère", "espéré"),
    ("préfère", "préféré"),
    ("lève", "levé"),
    ("mène", "mené"),
    ("sème", "semé"),
    ("achète", "acheté"),
    ("complète", "complété"),
    ("fête", "fêté"),
    ("arrête", "arrêté"),
    ("empêche", "empêché"),
    ("pèse", "pesé"),
    ("cède", "cédé"),
    ("accède", "accédé"),
    ("possède", "possédé"),
    ("procède", "procédé"),
    ("succède", "succédé"),
    ("règne", "régné"),
    ("révèle", "révélé"),
    ("gère", "géré"),
    ("gèle", "gelé"),
];

/// être forms, as typed (unaccented or accented) or already corrected ("être").
/// Used to spot passive voice / past participles after être: "a été identifie".
const ETRE_AUX: &[&str] = &[
    "ete", "été", "etre", "être", "est", "es", "sommes", "etes", "êtes", "sont", "etais", "étais",
    "etait", "était", "etions", "étions", "etiez", "étiez", "etaient", "étaient", "serai", "seras",
    "sera", "serons", "serez", "seront", "serais", "serait", "serions", "seriez", "seraient", "sois",
    "soit", "soyons", "soyez", "soient",
];

/// Past participles commonly typed without accents after être ("a été identifie",
/// "doit être prepare"). Kept explicit so adjectives ending in -e ("est utile",
/// "est rapide", "est complète") stay untouched.
const ETRE_PARTICIPLE: &[(&str, &str)] = &[
    ("prepare", "préparé"),
    ("prepares", "préparés"),
    ("identifie", "identifié"),
    ("identifies", "identifiés"),
    ("signale", "signalé"),
    ("signales", "signalés"),
    ("detecte", "détecté"),
    ("detectes", "détectés"),
    ("confirme", "confirmé"),
    ("confirmes", "confirmés"),
    ("termine", "terminé"),
    ("termines", "terminés"),
    ("publie", "publié"),
    ("publies", "publiés"),
    ("corrige", "corrigé"),
    ("corriges", "corrigés"),
    ("livre", "livré"),
    ("livres", "livrés"),
    ("planifie", "planifié"),
    ("planifies", "planifiés"),
    ("realise", "réalisé"),
    ("realises", "réalisés"),
    ("verifie", "vérifié"),
    ("verifies", "vérifiés"),
    ("teste", "testé"),
    ("testes", "testés"),
    ("deploye", "déployé"),
    ("deployes", "déployés"),
    ("supprime", "supprimé"),
    ("supprimes", "supprimés"),
    ("ajoute", "ajouté"),
    ("ajoutes", "ajoutés"),
    ("modifie", "modifié"),
    ("modifies", "modifiés"),
    ("integre", "intégré"),
    ("integres", "intégrés"),
    ("connecte", "connecté"),
    ("connectes", "connectés"),
    ("installe", "installé"),
    ("installes", "installés"),
    ("configure", "configuré"),
    ("configures", "configurés"),
    ("migre", "migré"),
    ("migres", "migrés"),
    ("sauvegarde", "sauvegardé"),
    ("sauvegardes", "sauvegardés"),
    ("envoye", "envoyé"),
    ("envoyes", "envoyés"),
    ("partage", "partagé"),
    ("partages", "partagés"),
    ("discute", "discuté"),
    ("discutes", "discutés"),
    ("decide", "décidé"),
    ("decides", "décidés"),
    ("reporte", "reporté"),
    ("reportes", "reportés"),
    ("annule", "annulé"),
    ("annules", "annulés"),
    ("accepte", "accepté"),
    ("acceptes", "acceptés"),
    ("refuse", "refusé"),
    ("refuses", "refusés"),
    ("propose", "proposé"),
    ("proposes", "proposés"),
    ("presente", "présenté"),
    ("presentes", "présentés"),
    ("oublie", "oublié"),
    ("oublies", "oubliés"),
    ("trouve", "trouvé"),
    ("trouves", "trouvés"),
    ("utilise", "utilisé"),
    ("utilises", "utilisés"),
    ("cree", "créé"),
    ("crees", "créés"),
    ("genere", "généré"),
    ("generes", "générés"),
    ("estime", "estimé"),
    ("estimes", "estimés"),
    ("evalue", "évalué"),
    ("evalues", "évalués"),
    ("calcule", "calculé"),
    ("calcules", "calculés"),
    ("mesure", "mesuré"),
    ("mesures", "mesurés"),
    ("compare", "comparé"),
    ("compares", "comparés"),
    ("contacte", "contacté"),
    ("contactes", "contactés"),
    ("informe", "informé"),
    ("informes", "informés"),
    ("forme", "formé"),
    ("formes", "formés"),
    ("qualifie", "qualifié"),
    ("qualifies", "qualifiés"),
    ("certifie", "certifié"),
    ("certifies", "certifiés"),
    ("simplifie", "simplifié"),
    ("simplifies", "simplifiés"),
    ("clarifie", "clarifié"),
    ("clarifies", "clarifiés"),
    ("implique", "impliqué"),
    ("impliques", "impliqués"),
    ("applique", "appliqué"),
    ("appliques", "appliqués"),
    ("indique", "indiqué"),
    ("indiques", "indiqués"),
    ("explique", "expliqué"),
    ("expliques", "expliqués"),
    ("precise", "précisé"),
    ("precises", "précisés"),
    ("note", "noté"),
    ("notes", "notés"),
    ("cite", "cité"),
    ("cites", "cités"),
    ("evoque", "évoqué"),
    ("evoques", "évoqués"),
    ("mentionne", "mentionné"),
    ("mentionnes", "mentionnés"),
    ("recommande", "recommandé"),
    ("recommandes", "recommandés"),
    ("demande", "demandé"),
    ("demandes", "demandés"),
    ("autorise", "autorisé"),
    ("autorises", "autorisés"),
    ("bloque", "bloqué"),
    ("bloques", "bloqués"),
    ("debloque", "débloqué"),
    ("debloques", "débloqués"),
    ("active", "activé"),
    ("actives", "activés"),
    ("desactive", "désactivé"),
    ("desactives", "désactivés"),
    ("demarre", "démarré"),
    ("demarres", "démarrés"),
    ("arrete", "arrêté"),
    ("arretes", "arrêtés"),
    ("lance", "lancé"),
    ("lances", "lancés"),
    ("stoppe", "stoppé"),
    ("stoppes", "stoppés"),
    ("ferme", "fermé"),
    ("fermes", "fermés"),
    ("remplace", "remplacé"),
    ("remplaces", "remplacés"),
    ("renomme", "renommé"),
    ("renommes", "renommés"),
    ("deplace", "déplacé"),
    ("deplaces", "déplacés"),
    ("copie", "copié"),
    ("copies", "copiés"),
    ("duplique", "dupliqué"),
    ("dupliques", "dupliqués"),
    ("importe", "importé"),
    ("importes", "importés"),
    ("exporte", "exporté"),
    ("exportes", "exportés"),
    ("synchronise", "synchronisé"),
    ("synchronises", "synchronisés"),
];

const NO_ER_AFTER_AUX: &[&str] = &[
    "fer", "cher", "hier", "fier", "amer", "enfer", "ether", "cancer", "danger", "hiver", "super",
    "leader", "manager", "server", "user", "paper", "cluster", "router", "container", "folder",
    "header", "footer", "trigger", "counter", "buffer", "master",
];

const NO_E_AFTER_AUX: &[&str] = &[
    "le", "de", "ce", "que", "ne", "se", "me", "te", "je", "elle", "cette", "toute", "autre",
    "meme", "être", "faire", "dire", "mettre", "prendre", "vivre", "suivre", "croire", "battre",
    "vendre", "perdre", "rendre", "descendre", "attendre", "entendre", "répondre", "confondre",
    "tordre", "mordre", "peindre", "craindre", "plaindre", "joindre", "résoudre", "clore",
    "rompre", "interrompre", "corrompre", "vaincre", "convaincre", "naître", "connaître",
    "paraître", "disparaître", "reconnaître", "accroître", "décroître", "plaire", "taire",
];

/// Unambiguous French words used to detect whether a line is French.
const FRENCH_MARKERS: &[&str] = &[
    "le", "la", "les", "une", "des", "de", "du", "et", "est", "dans", "pour", "que", "qu", "qui",
    "avec", "sur", "pas", "nous", "vous", "je", "tu", "il", "elle", "ils", "elles", "ce", "cet",
    "cette", "ces", "au", "aux", "sont", "etre", "ete", "avoir", "fait", "faire", "mais", "donc",
    "tres", "bien", "tout", "tous", "toute", "toutes", "sans", "sous", "entre", "vers", "chez",
    "comme", "aussi", "encore", "deja", "apres", "avant", "pendant", "depuis", "lorsque", "quand",
    "comment", "pourquoi", "combien", "mon", "ma", "mes", "ton", "ta", "tes", "sa", "ses", "notre",
    "nos", "votre", "vos", "leur", "leurs", "chaque", "autre", "autres", "moins", "beaucoup",
    "peu", "trop", "assez", "oui", "non", "merci", "bonjour", "salut", "aujourd", "hui",
    "demain", "hier", "maintenant", "toujours", "jamais", "rien", "personne", "quelque",
    "quelques", "plusieurs", "certains", "certaines", "tel", "telle", "celui", "celle", "ceux",
    "celles", "cela", "ceci", "ca", "voila", "voici", "peut", "faut", "doit", "doivent", "devons",
    "devez", "pouvons", "pouvez", "peuvent", "sommes", "etes", "etaient", "etait", "sera",
    "seront", "serait", "avons", "avez", "ont", "avait", "avaient", "aura", "aurons", "aurez",
    "auront", "vais", "allons", "allez", "vont", "veux", "veut", "voulons", "voulez", "veulent",
    "sais", "sait", "savons", "savez", "savent", "voir", "prendre", "mettre", "dire", "parler",
    "parle", "travailler", "travaille", "reunion", "reunions", "equipe", "projet", "dossier",
    "fichier", "compte", "rendu", "semaine", "mois", "annee", "matin", "soir", "midi",
];

fn contains_str(list: &[&str], s: &str) -> bool {
    list.iter().any(|x| *x == s)
}

fn has_accent(c: char) -> bool {
    matches!(
        c,
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'é' | 'è' | 'ê' | 'ë' | 'í' | 'ì' | 'î' | 'ï' | 'ó'
            | 'ò' | 'ô' | 'ö' | 'õ' | 'ú' | 'ù' | 'û' | 'ü' | 'ý' | 'ÿ' | 'ç' | 'ñ' | 'œ' | 'æ'
    )
}

fn is_word_char(c: char) -> bool {
    c.is_alphabetic()
}

fn is_vowel_start(c: char) -> bool {
    matches!(
        c.to_ascii_lowercase(),
        'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'h'
    ) || matches!(
        c,
        'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'é' | 'è' | 'ê' | 'ë' | 'í' | 'ì' | 'î' | 'ï' | 'ó'
            | 'ò' | 'ô' | 'ö' | 'õ' | 'ú' | 'ù' | 'û' | 'ü' | 'ý' | 'ÿ' | 'æ' | 'œ'
    )
}

enum Tok {
    Word(String),
    Other(String),
}

fn tokenize(line: &str) -> Vec<Tok> {
    let mut out: Vec<Tok> = Vec::new();
    let mut cur = String::new();
    let mut cur_word = false;
    for ch in line.chars() {
        let w = is_word_char(ch);
        if cur.is_empty() {
            cur.push(ch);
            cur_word = w;
        } else if w == cur_word {
            cur.push(ch);
        } else {
            out.push(if cur_word {
                Tok::Word(std::mem::take(&mut cur))
            } else {
                Tok::Other(std::mem::take(&mut cur))
            });
            cur.push(ch);
            cur_word = w;
        }
    }
    if !cur.is_empty() {
        out.push(if cur_word {
            Tok::Word(cur)
        } else {
            Tok::Other(cur)
        });
    }
    out
}

/// True when a line looks French (any accented letter or a French function word).
pub fn is_french_line(line: &str) -> bool {
    if line.chars().any(has_accent) {
        return true;
    }
    for tok in tokenize(line) {
        if let Tok::Word(w) = tok {
            let lower = w.to_lowercase();
            if contains_str(FRENCH_MARKERS, &lower) {
                return true;
            }
        }
    }
    false
}

fn in_lexicon(lower: &str) -> Option<&'static str> {
    for table in [LEXICON_A, LEXICON_B] {
        if let Some((_, v)) = table.iter().find(|(k, _)| *k == lower) {
            return Some(*v);
        }
    }
    None
}

fn is_all_upper(word: &str) -> bool {
    let mut has_alpha = false;
    for c in word.chars() {
        if c.is_alphabetic() {
            has_alpha = true;
            if !c.is_uppercase() {
                return false;
            }
        }
    }
    has_alpha && word.chars().count() >= 2
}

fn match_case(original: &str, corrected: &str) -> String {
    if is_all_upper(original) {
        return corrected.to_uppercase();
    }
    let mut chars = original.chars();
    if let Some(first) = chars.next() {
        if first.is_uppercase() {
            let mut out = String::with_capacity(corrected.len());
            let mut up = corrected.chars();
            if let Some(c) = up.next() {
                out.extend(c.to_uppercase());
            }
            out.push_str(up.as_str());
            return out;
        }
    }
    corrected.to_string()
}

/// Applies accent restoration to a whole text, line by line.
pub fn correct_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    for part in input.split_inclusive('\n') {
        let (line, nl) = match part.strip_suffix('\n') {
            Some(l) => (l, "\n"),
            None => (part, ""),
        };
        if line.trim().is_empty() || !is_french_line(line) {
            out.push_str(line);
        } else {
            out.push_str(&correct_line(line));
        }
        out.push_str(nl);
    }
    out
}

fn strip_punct(s: &str) -> &str {
    s.trim_matches(|c: char| !c.is_alphabetic())
}

fn preceding_word(tokens: &[Tok], idx: usize) -> Option<(String, String)> {
    let mut j = idx;
    while j > 0 {
        j -= 1;
        if let Tok::Word(w) = &tokens[j] {
            let sep = match tokens.get(j + 1) {
                Some(Tok::Other(o)) => o.clone(),
                _ => String::new(),
            };
            return Some((w.to_lowercase(), sep));
        }
    }
    None
}

fn preceding_word_index(tokens: &[Tok], idx: usize) -> Option<usize> {
    let mut j = idx;
    while j > 0 {
        j -= 1;
        if matches!(&tokens[j], Tok::Word(_)) {
            return Some(j);
        }
    }
    None
}

fn following_word(tokens: &[Tok], idx: usize) -> Option<String> {
    let mut j = idx + 1;
    while j < tokens.len() {
        if let Tok::Word(w) = &tokens[j] {
            return Some(w.to_lowercase());
        }
        j += 1;
    }
    None
}

fn next_corrected_word(tokens: &[Tok], corrected: &[Option<String>], idx: usize) -> String {
    let mut j = idx + 1;
    while j < tokens.len() {
        if let Tok::Word(w) = &tokens[j] {
            let c = corrected[j].as_deref().unwrap_or(w.as_str());
            return strip_punct(c).to_lowercase();
        }
        j += 1;
    }
    String::new()
}

const PAST_PARTICIPLES: &[&str] = &[
    "fait", "dit", "mis", "pris", "vu", "eu", "pu", "su", "voulu", "tenu", "venu", "devenu",
    "revenu", "ouvert", "offert", "permis", "promis", "appris", "compris", "entrepris", "surpris",
    "repris", "assis", "ecrit", "décrit", "inscrit", "prescrit", "mort", "né", "vécu", "reçu",
    "aperçu", "déçu", "conçu", "produit", "conduit", "construit", "craint", "joint", "peint",
    "rompu", "corrompu", "interrompu", "résolu", "acquis", "conquis", "requis", "poursuivi",
    "servi", "senti", "menti", "parti", "sorti", "dormi", "couru", "fallu", "valu", "apparu",
    "disparu", "paru", "comparu", "accru", "décru", "besoin", "pour", "lieu", "raison", "tort",
    "peur", "envie",
];

const NOUNS_IN_E: &[&str] = &[
    "côté", "côtés", "café", "cafés", "comité", "degré", "degrés", "traité", "traités", "été",
    "étés", "marché", "marchés", "résumé", "résumés", "projet", "projets",
];

fn looks_like_participle(next: &str) -> bool {
    if next.is_empty() {
        return false;
    }
    if contains_str(PAST_PARTICIPLES, next) {
        return true;
    }
    if contains_str(NOUNS_IN_E, next) {
        return false;
    }
    next.ends_with('é') || next.ends_with("és") || next.ends_with("ée") || next.ends_with("ées")
}

fn correct_line(line: &str) -> String {
    let mut tokens = tokenize(line);

    // 1. Restore elisions written with a space: "l equipe" -> "l'equipe".
    for i in 0..tokens.len() {
        let is_elidable = matches!(
            &tokens[i],
            Tok::Word(w) if contains_str(ELIDABLE, &w.to_lowercase())
        );
        if !is_elidable {
            continue;
        }
        let mut j = i + 1;
        let mut sep_ok = false;
        while j < tokens.len() {
            match &tokens[j] {
                Tok::Other(o) => {
                    let trimmed = o.trim_matches(|c: char| c == ' ' || c == '\t');
                    if trimmed.is_empty() || trimmed == "'" || trimmed == "\u{2019}" {
                        sep_ok = true;
                        j += 1;
                    } else {
                        break;
                    }
                }
                Tok::Word(next) => {
                    let starts = next.chars().next().map(is_vowel_start).unwrap_or(false);
                    if sep_ok && starts && j > i + 1 {
                        tokens[j - 1] = Tok::Other("'".to_string());
                    }
                    break;
                }
            }
        }
    }

    let n = tokens.len();
    // Phase A: lexicon, accents and past-participle endings (using the raw auxiliary before).
    let mut corrected: Vec<Option<String>> = vec![None; n];
    for i in 0..n {
        let original = match &tokens[i] {
            Tok::Word(w) => w.clone(),
            Tok::Other(_) => continue,
        };
        if original.chars().any(has_accent) {
            corrected[i] = Some(original);
            continue;
        }
        let lower = original.to_lowercase();
        if lower.chars().count() == 1 && lower != "a" {
            corrected[i] = Some(lower);
            continue;
        }
        let prev = preceding_word(&tokens, i);
        let prev_lower = prev.as_ref().map(|(w, _)| w.clone()).unwrap_or_default();
        let prev2_lower = preceding_word_index(&tokens, i)
            .and_then(|pi| preceding_word_index(&tokens, pi))
            .and_then(|p2| match &tokens[p2] {
                Tok::Word(w) => Some(w.to_lowercase()),
                _ => None,
            })
            .unwrap_or_default();
        let mut c = in_lexicon(&lower)
            .map(|s| s.to_string())
            .unwrap_or_else(|| lower.clone());

        // Feminine past participles: "reportee" -> "reportée", "reportees" -> "reportées".
        if c == lower && lower.chars().count() >= 4 {
            if lower.ends_with("ees") && lower.chars().count() >= 5 {
                c = format!("{}ées", &lower[..lower.len() - 3]);
            } else if lower.ends_with("ee") {
                c = format!("{}ée", &lower[..lower.len() - 2]);
            }
        }

        // "a + -er" after a non-pronoun subject is the preposition "à" + infinitive,
        // not the auxiliary "a" + past participle.
        let a_plus_infinitive = prev_lower == "a"
            && lower.ends_with("er")
            && !contains_str(SUBJECT_PRONOUNS, &prev2_lower);

        // Past-participle endings after an avoir auxiliary: "j'ai mange" -> "mangé".
        if !a_plus_infinitive && contains_str(AVOIR_AUX, &prev_lower) && c.chars().count() >= 4 {
            if let Some((_, fixed)) = PARTICIPLE_FIX.iter().find(|(k, _)| *k == c) {
                c = (*fixed).to_string();
            } else if c.ends_with("er")
                && !contains_str(NO_ER_AFTER_AUX, &lower)
                && c.chars().count() > 3
            {
                let mut base = c[..c.len() - 2].to_string();
                base.push('é');
                c = base;
            } else if c.ends_with('e') && !contains_str(NO_E_AFTER_AUX, &c) {
                let mut base = c[..c.len() - 1].to_string();
                base.push('é');
                c = base;
            }
        }

        // Passive voice / past participle after être: "a été identifie" -> "a été identifié",
        // "doit etre prepare" -> "doit être préparé", including coordinated participles
        // ("a été identifie et corrige" -> "a été identifié et corrigé").
        let mut participle_context = contains_str(ETRE_AUX, &prev_lower);
        if !participle_context && (prev_lower == "et" || prev_lower == "ou") {
            if let Some(pi) = preceding_word_index(&tokens, i) {
                if let Some(p2) = preceding_word_index(&tokens, pi) {
                    let raw2 = match &tokens[p2] {
                        Tok::Word(w) => w.to_lowercase(),
                        _ => String::new(),
                    };
                    if let Some((_, fixed2)) =
                        ETRE_PARTICIPLE.iter().find(|(k, _)| *k == raw2)
                    {
                        if corrected[p2].as_deref() == Some(*fixed2) {
                            participle_context = true;
                        }
                    }
                }
            }
        }
        if participle_context {
            if let Some((_, fixed)) = ETRE_PARTICIPLE.iter().find(|(k, _)| *k == lower) {
                c = (*fixed).to_string();
            }
        }
        corrected[i] = Some(c);
    }

    // Phase B: context-sensitive homographs, now that neighbours are known.
    for i in 0..n {
        let original = match &tokens[i] {
            Tok::Word(w) => w.clone(),
            Tok::Other(_) => continue,
        };
        if original.chars().any(has_accent) {
            continue;
        }
        let lower = original.to_lowercase();
        let base = corrected[i].clone().unwrap_or_else(|| lower.clone());
        let base = if matches!(lower.as_str(), "a" | "ou" | "des" | "la" | "du" | "sur") {
            let prev = preceding_word(&tokens, i);
            let prev_lower = prev.as_ref().map(|(w, _)| w.clone()).unwrap_or_default();
            let prev_sep = prev.as_ref().map(|(_, s)| s.clone()).unwrap_or_default();
            let next_corr = next_corrected_word(&tokens, &corrected, i);
            let next_raw = strip_punct(&following_word(&tokens, i).unwrap_or_default()).to_string();
            let next2 = next_raw_after(&tokens, i);
            context_word(&lower, &prev_lower, &prev_sep, &next_corr, &next_raw, &next2)
                .map(|s| s.to_string())
                .unwrap_or(base)
        } else {
            context_word(
                &lower,
                &preceding_word(&tokens, i).map(|(w, _)| w).unwrap_or_default(),
                &preceding_word(&tokens, i).map(|(_, s)| s).unwrap_or_default(),
                &next_corrected_word(&tokens, &corrected, i),
                &strip_punct(&following_word(&tokens, i).unwrap_or_default()).to_string(),
                &next_raw_after(&tokens, i),
            )
            .map(|s| s.to_string())
            .unwrap_or(base)
        };
        tokens[i] = Tok::Word(match_case(&original, &base));
    }

    // Phase C: fuse "peut etre" (already accented to "peut être") into "peut-être".
    let mut i = 0;
    while i + 2 < tokens.len() {
        let is_peut = matches!(&tokens[i], Tok::Word(w) if w.to_lowercase() == "peut");
        let next_is_etre = matches!(&tokens[i + 2], Tok::Word(w) if w.to_lowercase() == "être");
        if is_peut && next_is_etre {
            let fused = match &tokens[i] {
                Tok::Word(w) if w.chars().next().map(|c| c.is_uppercase()).unwrap_or(false) => "Peut-être".to_string(),
                _ => "peut-être".to_string(),
            };
            tokens[i] = Tok::Word(fused);
            tokens[i + 1] = Tok::Other(String::new());
            tokens[i + 2] = Tok::Other(String::new());
            i += 3;
            continue;
        }
        i += 1;
    }

    let mut out = String::with_capacity(line.len() + 8);
    for t in tokens {
        match t {
            Tok::Word(w) | Tok::Other(w) => out.push_str(&w),
        }
    }
    out
}

/// The word after next (raw, lowercased) — used to spot "où elle est".
fn next_raw_after(tokens: &[Tok], idx: usize) -> String {
    let mut count = 0;
    let mut j = idx + 1;
    while j < tokens.len() {
        if let Tok::Word(w) = &tokens[j] {
            count += 1;
            if count == 2 {
                return strip_punct(&w.to_lowercase()).to_string();
            }
        }
        j += 1;
    }
    String::new()
}

/// Context-sensitive words that share an unaccented spelling.
fn context_word(
    lower: &str,
    prev: &str,
    prev_sep: &str,
    next_corr: &str,
    next_raw: &str,
    next2: &str,
) -> Option<&'static str> {
    match lower {
        "a" => {
            if prev.is_empty() {
                Some("à")
            } else if contains_str(SUBJECT_PRONOUNS, prev)
                || prev == "qu"
                || prev == "y"
                || prev == "en"
            {
                Some("a")
            } else if looks_like_participle(next_corr) {
                Some("a")
            } else if contains_str(PAST_PARTICIPLES, next_raw) {
                Some("a")
            } else if next_corr == "été" || next_raw == "ete" || next_raw == "été" {
                // Passé composé: "il a été livré", not "il à été livré".
                Some("a")
            } else {
                Some("à")
            }
        }
        "ou" => {
            if contains_str(OU_LOCATION_PREV, prev)
                || contains_str(OU_NEXT, next_corr)
                || contains_str(OU_NEXT, next_raw)
                || contains_str(SUBJECT_PRONOUNS, next_corr)
                || contains_str(SUBJECT_PRONOUNS, next2)
                || matches!(prev, "l" | "d" | "par" | "jusque" | "jusqu" | "de" | "des" | "vers")
            {
                Some("où")
            } else {
                Some("ou")
            }
        }
        "des" => {
            if contains_str(DES_NEXT, next_raw) || contains_str(DES_NEXT, next_corr) {
                Some("dès")
            } else {
                Some("des")
            }
        }
        "la" => {
            if next_raw == "ou" || next_corr == "où" {
                Some("là")
            } else if prev_sep.contains('-')
                && (contains_str(LA_HYPHEN_PREV, prev) || contains_str(LA_HYPHEN_NEXT, next_raw))
            {
                Some("là")
            } else {
                Some("la")
            }
        }
        "du" => {
            if contains_str(AVOIR_AUX, prev) {
                Some("dû")
            } else {
                Some("du")
            }
        }
        "sur" => {
            if next_raw == "que" || contains_str(SURE_PREV, prev) {
                Some("sûr")
            } else {
                Some("sur")
            }
        }
        "resume" => {
            if contains_str(SUBJECT_PRONOUNS, prev) {
                Some("résume")
            } else {
                Some("résumé")
            }
        }
        "resumes" => {
            if contains_str(SUBJECT_PRONOUNS, prev) {
                Some("résumes")
            } else {
                Some("résumés")
            }
        }
        "resument" => Some("résument"),
        "marche" => {
            if contains_str(DETERMINERS, prev) {
                Some("marché")
            } else {
                None
            }
        }
        "marches" => {
            if contains_str(DETERMINERS, prev) {
                Some("marchés")
            } else {
                None
            }
        }
        "ca" => Some("ça"),
        "dela" => Some("delà"),
        "jusqua" => Some("jusqu'à"),
        "peutetre" => Some("peut-être"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_english_untouched() {
        for s in [
            "Hello world, this is a test.",
            "The team meeting is on Monday and we will resume the call.",
            "I will send the summary after this call.",
            "Let's keep the beta launch on the 28th, and we will decide next week.",
        ] {
            assert_eq!(correct_text(s), s, "changed: {s}");
        }
    }

    #[test]
    fn keeps_existing_accents() {
        let s = "Réunion déjà terminée, très bien.";
        assert_eq!(correct_text(s), s);
    }

    #[test]
    fn restores_nouns_and_elisions() {
        assert_eq!(
            correct_text("resume de la reunion de l equipe"),
            "résumé de la réunion de l'équipe"
        );
        assert_eq!(
            correct_text("les donnees de la presentation sont pretes"),
            "les données de la présentation sont prêtes"
        );
    }

    #[test]
    fn restores_a_and_ou_context() {
        assert_eq!(
            correct_text("il a mange a la cantine apres la reunion"),
            "il a mangé à la cantine après la réunion"
        );
        assert_eq!(
            correct_text("ou est la salle de reunion? je ne sais pas ou elle est."),
            "où est la salle de réunion? je ne sais pas où elle est."
        );
        assert_eq!(correct_text("il y a une reunion"), "il y a une réunion");
    }

    #[test]
    fn restores_past_participles_and_auxiliaries() {
        assert_eq!(
            correct_text("nous avons discute des nouveaux objectifs et des resultats"),
            "nous avons discuté des nouveaux objectifs et des résultats"
        );
        assert_eq!(
            correct_text("l equipe a developpe une nouvelle methode de travail"),
            "l'équipe a développé une nouvelle méthode de travail"
        );
        assert_eq!(
            correct_text("la reunion est reportee a demain"),
            "la réunion est reportée à demain"
        );
        assert_eq!(correct_text("j ai du partir"), "j'ai dû partir");
    }

    #[test]
    fn restores_passive_participles_after_etre() {
        assert_eq!(
            correct_text("le probleme a ete identifie et corrige"),
            "le problème a été identifié et corrigé"
        );
        assert_eq!(
            correct_text("le support doit etre prepare avant vendredi"),
            "le support doit être préparé avant vendredi"
        );
        assert_eq!(
            correct_text("les fichiers sont envoyes et le rapport est publie"),
            "les fichiers sont envoyés et le rapport est publié"
        );
        // Adjective-like words after être must stay untouched.
        assert_eq!(
            correct_text("le rapport est utile et la liste est complete"),
            "le rapport est utile et la liste est complète"
        );
    }

    #[test]
    fn restores_adverbs_apostrophes_and_des() {
        assert_eq!(
            correct_text("c est tres important pour la securite et la qualite"),
            "c'est très important pour la sécurité et la qualité"
        );
        assert_eq!(
            correct_text("des demain nous serons prets a presenter le projet"),
            "dès demain nous serons prêts à présenter le projet"
        );
        assert_eq!(
            correct_text("peut etre qu il faut verifier les numeros"),
            "peut-être qu'il faut vérifier les numéros"
        );
        assert_eq!(
            correct_text("c est deja fini, merci a tous"),
            "c'est déjà fini, merci à tous"
        );
    }

    #[test]
    fn restores_uppercase_lines() {
        assert_eq!(
            correct_text("REUNION TRES IMPORTANTE"),
            "RÉUNION TRÈS IMPORTANTE"
        );
    }

    #[test]
    fn handles_homographs() {
        assert_eq!(correct_text("je resume le dossier"), "je résume le dossier");
        assert_eq!(correct_text("le resume du dossier"), "le résumé du dossier");
        assert_eq!(correct_text("le marche est ouvert"), "le marché est ouvert");
        assert_eq!(correct_text("il marche vite"), "il marche vite");
    }
}
