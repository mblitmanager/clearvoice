use crate::model::{ActionItem, Meeting, Summary};
use std::collections::{HashMap, HashSet};

const STOPWORDS: &[&str] = &[
    "the", "and", "for", "that", "this", "with", "from", "have", "has", "had", "was", "were",
    "are", "you", "your", "our", "they", "them", "their", "there", "then", "than", "what",
    "when", "where", "which", "who", "whom", "how", "why", "can", "could", "would", "should",
    "will", "shall", "may", "might", "must", "about", "into", "over", "under", "after", "before",
    "between", "during", "just", "very", "also", "not", "but", "all", "any", "some", "more",
    "most", "much", "many", "one", "two", "out", "off", "its", "it's", "is", "be", "been",
    "being", "did", "does", "doing", "done", "get", "got", "let", "lets", "let's", "please",
    "today", "now", "here", "okay", "ok", "yes", "yeah", "thanks", "thank", "hello", "good",
    "les", "des", "une", "dans", "pour", "avec", "sur", "pas", "que", "qui", "quoi", "est",
    "sont", "nous", "vous", "ils", "elles", "mais", "ou", "et", "en", "du", "au", "aux", "ce",
    "cette", "ces", "mon", "ma", "mes", "ton", "ta", "tes", "son", "sa", "ses", "leur", "leurs",
    "quel", "quelle", "quels", "quelles", "combien", "pourquoi", "comment", "quand", "peux",
    "peut", "donne", "moi", "toi", "nous", "avez", "ont", "fait", "faire", "dit", "dans",
    "on", "in", "at", "to", "of", "by", "or", "as", "an", "if", "we", "i", "me", "my", "he",
    "she", "his", "her", "us", "no", "so", "do", "up", "am", "were", "been", "being", "this",
    "these", "those", "its", "it", "a", "s", "t", "d", "ll", "re", "ve", "m",
    "le", "la", "de", "un", "je", "tu", "il", "elle", "ne", "se", "y", "à", "été", "être",
    "avoir", "ai", "as", "avons", "suis", "sommes", "êtes", "était", "sera", "seront", "par",
    "plus", "très", "tout", "tous", "toute", "toutes", "aussi", "bien", "donc", "car", "si",
    "ou", "où", "alors", "cela", "ça", "ceci", "celui", "celle", "ceux", "notre", "nos",
    "votre", "vos", "même", "encore", "déjà", "ici", "là", "comme", "entre", "sans", "sous",
    "après", "avant", "depuis", "pendant", "vers", "chez", "merci", "bonjour", "oui", "non",
    "va", "vais", "allons", "vont", "doit", "faut", "peut-être", "qu'il", "c'est",
];

const ACTION_CUES: &[&str] = &[
    "will ", "need to ", "needs to ", "should ", "must ", "have to ", "has to ", "action item",
    "todo", "to-do", "follow up", "follow-up", "please ", " let's ", "let's ", "by monday",
    "by tuesday", "by wednesday", "by thursday", "by friday", "by saturday", "by sunday",
    "by tomorrow", "by next ", "deadline", "i'll ", "we'll ", "you'll ", "can finish",
    "can send", "is going to", "are going to", "agreed. ",
    "il faut", "il faudra", "il faudrait", "nous devons", "je dois", "tu dois", "vous devez",
    " doit ", " doivent ", "devons", "merci de ", "merci d'", "veuillez", "peux-tu",
    "pouvez-vous", "je vais ", "nous allons", "on va ", "va falloir", "je m'en charge",
    "je m'occupe", "s'occupe de", "je peux terminer", "je peux envoyer", "je peux préparer",
    "d'ici ", "avant lundi", "avant mardi", "avant mercredi", "avant jeudi", "avant vendredi",
    "avant samedi", "avant dimanche", "avant demain", "avant la fin", "avant le ",
    "échéance", "à faire", "action à", "prochaine étape", "prochaines étapes",
    "enverrai", "enverra ", "enverrons", "enverrez", "partagerai", "partagera ", "partagerons",
    "ajouterai", "ajoutera ", "ajouterons", "terminerai", "terminera ", "terminerons",
    "livrerai", "livrera ", "livrerons", "préparerai", "préparera ", "préparerons",
    "fournirai", "fournira ", "fournirons", "importerai", "importera ", "importerons",
    "planifierai", "planifiera ", "planifierons", "planifions", "soumettrai", "soumettrons",
    "mettrai", "mettra ", "mettrons", "ferai", "fera ", "ferons", "transmettrai", "transmettra ",
    "contacterai", "contactera ", "rappellerai", "rappellera ", "relancerai", "relancera ",
    "vérifierai", "vérifiera ", "vérifierons", "corrigerai", "corrigera ", "corrigerons",
    "je mets à jour", "je confirme", "j'envoie", "je partage", "je prépare", "je m'engage",
];

/// Polite openings that look like requests but are not action items.
const GREETING_CUES: &[&str] = &[
    "merci de participer", "merci d'être", "merci de votre", "merci d'avoir",
];

const DECISION_CUES: &[&str] = &[
    "decided", "agree", "agreed", "approved", "approve", "we'll go with", "we will go with",
    "let's keep", "conclusion", "final decision", "chose", "have chosen", "sign off",
    "signed off", "ship it", "launch date on",
    "décidé", "décidons", "décision", "avons convenu", "c'est convenu", "est convenu",
    "sommes convenus", "c'est d'accord", "nous sommes d'accord", "sommes tous d'accord",
    "validé", "validons", "approuvé", "approuvons", "retenu", "retenons", "avons choisi",
    "choisissons", "opté", "optons", "tranché", "c'est acté", "actons", "gardons",
    "c'est le plan", "on part sur", "nous partons sur",
];

const RISK_CUES: &[&str] = &[
    "risk", "concern", "concerned", "blocked", "blocker", "delay", "might ", "may take",
    "issue", "problem", "waiting on", "unclear", "depends", "not sure", "could create",
    "could be", "drop-off", "drop off", "outdated", "too long", "overload", "tight",
    "risque", "problème", "souci", "inquiét", "inquièt", "préoccup", "bloqué", "bloquant",
    "blocage", "retard", "en attente", "obsolète", "trop long", "trop court", "trop cher",
    "surcharg", "dépend de", "pas sûr", "pas certaine", "pas certain", "incertain", "flou",
    "pourrait ", "pourraient ", "danger", "difficulté", "erreur", "panne", "abandonnent",
    "point de vigilance", "attention à", "manque de",
];

pub fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        cur.push(c);
        let boundary = matches!(c, '.' | '!' | '?' | ';' | '\n');
        if boundary {
            // Keep decimals and abbreviations simple: boundary if next is whitespace/end.
            let next_is_space = chars.peek().map(|n| n.is_whitespace()).unwrap_or(true);
            if next_is_space || c == '\n' {
                let t = cur.trim().to_string();
                if !t.is_empty() {
                    out.push(t);
                }
                cur.clear();
            }
        }
    }
    let t = cur.trim().to_string();
    if !t.is_empty() {
        out.push(t);
    }
    out
}

pub fn tokens(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '-'))
        .map(|w| {
            let w = w.trim_matches(|c| c == '\'' || c == '-');
            match w.split_once('\'') {
                Some(("l" | "d" | "j" | "c" | "n" | "s" | "m" | "t" | "qu" | "jusqu" | "lorsqu", rest)) => rest.to_string(),
                _ => w.to_string(),
            }
        })
        .filter(|w| w.len() >= 2 && !STOPWORDS.contains(&w.as_str()))
        .collect()
}

fn clean_sentence(s: &str) -> String {
    let t = s.trim();
    let mut out = t.to_string();
    if !out.ends_with('.') && !out.ends_with('!') && !out.ends_with('?') {
        out.push('.');
    }
    out
}

fn is_question(s: &str) -> bool {
    s.trim_end().ends_with('?')
}

fn lower_has_any(lower: &str, cues: &[&str]) -> bool {
    let lower = lower.replace('’', "'");
    cues.iter().any(|c| lower.contains(c))
}

fn flagged(meeting: &Meeting, cues: &[&str], include_speakers: bool, skip_questions: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for seg in &meeting.segments {
        for sentence in split_sentences(&seg.text) {
            if skip_questions && is_question(&sentence) {
                continue;
            }
            let lower = format!(" {} ", sentence.to_lowercase());
            if !lower_has_any(&lower, cues) {
                continue;
            }
            if skip_questions && lower_has_any(&lower, GREETING_CUES) {
                continue;
            }
            if tokens(&sentence).len() < 3 {
                continue;
            }
            let clean = clean_sentence(&sentence);
            let key: String = clean.to_lowercase().chars().take(42).collect();
            if !seen.insert(key) {
                continue;
            }
            if include_speakers {
                out.push(format!("{} : {}", seg.speaker, clean));
            } else {
                out.push(clean);
            }
        }
    }
    out
}

pub fn extract_actions(meeting: &Meeting, include_speakers: bool) -> Vec<ActionItem> {
    flagged(meeting, ACTION_CUES, include_speakers, true)
        .into_iter()
        .map(|text| ActionItem { text, done: false })
        .collect()
}

pub fn extract_decisions(meeting: &Meeting, include_speakers: bool) -> Vec<String> {
    flagged(meeting, DECISION_CUES, include_speakers, false)
}

pub fn extract_risks(meeting: &Meeting, include_speakers: bool) -> Vec<String> {
    flagged(meeting, RISK_CUES, include_speakers, false)
}

pub fn summarize(
    meeting: &Meeting,
    length: &str,
    include_speakers: bool,
    engine: &str,
    generated_at: &str,
) -> Summary {
    let k = match length {
        "short" => 3,
        "long" => 8,
        _ => 5,
    };
    let mut sents: Vec<(&str, String)> = Vec::new();
    for seg in &meeting.segments {
        for s in split_sentences(&seg.text) {
            sents.push((seg.speaker.as_str(), s));
        }
    }
    let mut freq: HashMap<String, f32> = HashMap::new();
    for (_, s) in &sents {
        for t in tokens(s) {
            *freq.entry(t).or_insert(0.0) += 1.0;
        }
    }
    let mut scored: Vec<(f32, usize)> = Vec::new();
    for (i, (_, s)) in sents.iter().enumerate() {
        let tk = tokens(s);
        if tk.len() < 3 {
            continue;
        }
        let base: f32 = tk.iter().map(|w| freq.get(w).copied().unwrap_or(0.0)).sum::<f32>()
            / (tk.len() as f32).sqrt();
        let lower = s.to_lowercase();
        let mut sc = base;
        if lower_has_any(&lower, ACTION_CUES) || lower_has_any(&lower, DECISION_CUES) {
            sc *= 1.28;
        }
        if lower_has_any(&lower, RISK_CUES) {
            sc *= 1.1;
        }
        sc *= 1.0 / (1.0 + 0.15 * i as f32);
        scored.push((sc, i));
    }
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut chosen: Vec<usize> = scored.into_iter().take(k).map(|(_, i)| i).collect();
    chosen.sort_unstable();

    let bullets: Vec<String> = chosen
        .iter()
        .map(|&i| {
            let (speaker, sentence) = &sents[i];
            let clean = clean_sentence(sentence);
            if include_speakers {
                format!("{} : {}", speaker, clean)
            } else {
                clean
            }
        })
        .collect();

    let overview = if chosen.is_empty() {
        format!("Aucun contenu de transcription n'est encore disponible pour « {} ».", meeting.title)
    } else {
        let parts: Vec<String> = chosen
            .iter()
            .take(2)
            .map(|&i| clean_sentence(&sents[i].1))
            .collect();
        parts.join(" ")
    };

    Summary {
        overview,
        bullets,
        action_items: extract_actions(meeting, include_speakers),
        decisions: extract_decisions(meeting, include_speakers),
        risks: extract_risks(meeting, include_speakers),
        engine: engine.to_string(),
        generated_at: generated_at.to_string(),
    }
}

fn is_french(q: &str) -> bool {
    let accented = q
        .chars()
        .any(|c| "àâäéèêëîïôöùûüçœ".contains(c));
    if accented {
        return true;
    }
    let strong = [
        "resume", "résume", "résumé", "quels", "quelles", "décision", "decisions", "pourquoi",
        "combien", "peux-tu", "peux tu", "donne-moi", "donne moi", "qu'est", "qu’est", "bonjour",
        "merci", "selon", "s'il te", "fait un", "fait une", "liste les", "quels sont",
    ];
    if strong.iter().any(|m| q.contains(m)) {
        return true;
    }
    let soft = [
        " les ", " des ", " une ", " dans ", " avec ", " pour ", " qui ", " quoi ", " quand ",
        " comment ", " action ", " actions ", " risque ", " risques ", " notes ", " réunion ",
        " reunion ", " points ",
    ];
    soft.iter().filter(|m| q.contains(**m)).count() >= 2
}

fn fmt_secs(s: u32) -> String {
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn truncate(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn bullets_from_summary(sum: &Summary, limit: usize) -> String {
    sum.bullets
        .iter()
        .take(limit)
        .map(|b| format!("• {}", b))
        .collect::<Vec<_>>()
        .join("\n")
}

fn draft_email(meeting: &Meeting, sum: &Summary, french: bool) -> String {
    let mut out = String::new();
    if french {
        out.push_str(&format!("Objet : Suivi — {}\n\n", meeting.title));
        out.push_str("Bonjour à toutes et à tous,\n\nMerci pour la réunion. Voici les points clés :\n");
        for b in sum.bullets.iter().take(4) {
            out.push_str(&format!("• {}\n", b));
        }
        out.push_str("\nPoints d'action :\n");
        if sum.action_items.is_empty() {
            out.push_str("• Aucune action explicite n'a été relevée.\n");
        } else {
            for a in sum.action_items.iter().take(6) {
                out.push_str(&format!("• {}\n", a.text));
            }
        }
        out.push_str("\nCordialement,\n[Votre nom]\n");
    } else {
        out.push_str(&format!("Subject: Follow-up — {}\n\n", meeting.title));
        out.push_str("Hi team,\n\nThanks for the great discussion. Here are the key points:\n");
        for b in sum.bullets.iter().take(4) {
            out.push_str(&format!("• {}\n", b));
        }
        out.push_str("\nAction items:\n");
        if sum.action_items.is_empty() {
            out.push_str("• No explicit action items were found in the transcript.\n");
        } else {
            for a in sum.action_items.iter().take(6) {
                out.push_str(&format!("• {}\n", a.text));
            }
        }
        out.push_str("\nBest regards,\n[Your name]\n");
    }
    out
}

fn empty_summary_note(meeting: &Meeting, french: bool) -> String {
    if meeting.segments.is_empty() {
        if french {
            format!("La note « {} » n'a pas encore de transcription.", meeting.title)
        } else {
            format!("“{}” has no transcript yet.", meeting.title)
        }
    } else {
        String::new()
    }
}

/// Built-in, fully offline answer generator. `ctx` is the list of meetings in scope.
pub fn answer(question: &str, ctx: &[&Meeting], length: &str, include_speakers: bool) -> String {
    let q = question.trim();
    if q.is_empty() {
        return String::new();
    }
    let ql = q.to_lowercase();
    let french = is_french(&ql);
    let engine_note = if french {
        "— Réponse générée sur cet appareil par le moteur intégré (extractif)."
    } else {
        "— Answered on this device by the built-in extractive engine."
    };

    if ctx.is_empty() {
        return if french {
            "Aucune note n'est sélectionnée. Choisissez une réunion dans « Notes » pour que je puisse répondre à partir de sa transcription.".to_string()
        } else {
            "No notes are in scope. Pick a meeting in Meeting Notes and I can answer from its transcript.".to_string()
        };
    }
    if ctx.iter().all(|m| m.segments.is_empty()) {
        let m = ctx[0];
        return empty_summary_note(m, french);
    }
    let single = ctx.len() == 1;

    let wants_summary = ["summar", "résum", "resum", "recap", "tl;dr", "overview", "synthèse", "synthese", "key points", "points clés", "points cles"]
        .iter()
        .any(|k| ql.contains(k));
    let wants_email = (ql.contains("email") || ql.contains("e-mail") || ql.contains("mail") || ql.contains("lettre"))
        && (ql.contains("draft") || ql.contains("write") || ql.contains("rédige") || ql.contains("redige") || ql.contains("écris") || ql.contains("ecris") || ql.contains("follow-up") || ql.contains("follow up") || ql.contains("followup") || ql.contains("lettre"));
    let wants_actions = ["action item", "action items", "actions", "todo", "to-do", "to do", "tasks", "next steps", "à faire", "a faire", "points d'action", "points d’action"]
        .iter()
        .any(|k| ql.contains(k))
        || (ql.starts_with("what do i need to do") || ql.contains("what needs to be done"));
    let wants_decisions = ["decision", "décision", "decisions", "décisions", "decided", "décidé", "decide", "agreed on", "what was agreed"]
        .iter()
        .any(|k| ql.contains(k));
    let wants_risks = ["risk", "risks", "risque", "risques", "concern", "concerns", "blocker", "blocked", "problem", "problems", "problème", "problèmes", "issue", "issues"]
        .iter()
        .any(|k| ql.contains(k))
        && !ql.contains("who ");
    let wants_people = (ql.contains("who") && (ql.contains("attend") || ql.contains("particip") || ql.contains("present") || ql.contains("speaker") || ql.contains("on the call") || ql.contains("spoke")))
        || (ql.contains("qui") && (ql.contains("participe") || ql.contains("présent") || ql.contains("assiste") || ql.contains("intervient")))
        || ql.contains("participants") || ql.contains("speakers");
    let wants_duration = ql.contains("how long") || ql.contains("duration") || ql.contains("combien de temps") || ql.contains("durée") || ql.contains("duree");

    if wants_email {
        let mut out = String::new();
        for m in ctx.iter().take(3) {
            let sum = summarize(m, length, include_speakers, "Embedded", "now");
            if !single {
                out.push_str(&format!("--- {} ---\n", m.title));
            }
            out.push_str(&draft_email(m, &sum, french));
            out.push('\n');
        }
        out.push_str(engine_note);
        return out;
    }

    if wants_summary {
        let mut out = String::new();
        if french {
            out.push_str("Voici le résumé de vos notes :\n");
        } else {
            out.push_str("Here is the summary of your notes:\n");
        }
        for m in ctx.iter().take(3) {
            let sum = summarize(m, length, include_speakers, "Embedded", "now");
            if !single {
                out.push_str(&format!("\n{} ({})\n", m.title, crate::model::fmt_duration_long(m.duration_secs)));
            } else {
                out.push_str(&format!("\n{}\n", m.title));
            }
            out.push_str(&format!("{}\n", sum.overview));
            if !sum.bullets.is_empty() {
                out.push_str(if french { "\nPoints clés :\n" } else { "\nKey points:\n" });
                out.push_str(&bullets_from_summary(&sum, if length == "long" { 8 } else { 5 }));
                out.push('\n');
            }
            if !sum.action_items.is_empty() {
                out.push_str(if french { "\nActions à retenir :\n" } else { "\nAction items:\n" });
                for a in sum.action_items.iter().take(5) {
                    out.push_str(&format!("• {}\n", a.text));
                }
            }
            if !single {
                out.push('\n');
            }
        }
        out.push_str(engine_note);
        return out;
    }

    if wants_actions {
        let mut out = String::new();
        let mut count = 0;
        for m in ctx.iter().take(4) {
            let actions = extract_actions(m, include_speakers);
            if actions.is_empty() {
                continue;
            }
            if !single {
                out.push_str(&format!("\n{}:\n", m.title));
            }
            for a in actions {
                count += 1;
                out.push_str(&format!("{}. {}\n", count, a.text));
            }
        }
        if count == 0 {
            return if french {
                format!("Je n'ai trouvé aucune action explicite dans ces notes. Essayez de demander un résumé ou les décisions.\n\n{}", engine_note)
            } else {
                format!("I couldn't find explicit action items in these notes. Try asking for a summary or the decisions.\n\n{}", engine_note)
            };
        }
        let header = if french { "Points d'action trouvés dans vos notes :\n" } else { "Action items found in your notes:\n" };
        return format!("{}{}\n{}", header, out.trim_end(), engine_note);
    }

    if wants_decisions {
        let mut out = String::new();
        let mut count = 0;
        for m in ctx.iter().take(4) {
            let items = extract_decisions(m, include_speakers);
            for it in items {
                count += 1;
                if !single {
                    out.push_str(&format!("• [{}] {}", m.title, it));
                } else {
                    out.push_str(&format!("• {}", it));
                }
                out.push('\n');
            }
        }
        if count == 0 {
            return if french {
                format!("Aucune décision explicite n'a été trouvée dans ces notes.\n\n{}", engine_note)
            } else {
                format!("No explicit decisions were found in these notes.\n\n{}", engine_note)
            };
        }
        let header = if french { "Décisions relevées :\n" } else { "Decisions found:\n" };
        return format!("{}{}\n{}", header, out.trim_end(), engine_note);
    }

    if wants_risks {
        let mut out = String::new();
        let mut count = 0;
        for m in ctx.iter().take(4) {
            let items = extract_risks(m, include_speakers);
            for it in items {
                count += 1;
                if !single {
                    out.push_str(&format!("• [{}] {}", m.title, it));
                } else {
                    out.push_str(&format!("• {}", it));
                }
                out.push('\n');
            }
        }
        if count == 0 {
            return if french {
                format!("Aucun risque ou point de vigilance n'a été relevé dans ces notes.\n\n{}", engine_note)
            } else {
                format!("I didn't find any risks or concerns in these notes.\n\n{}", engine_note)
            };
        }
        let header = if french { "Risques et points de vigilance :\n" } else { "Risks and concerns:\n" };
        return format!("{}{}\n{}", header, out.trim_end(), engine_note);
    }

    if wants_people {
        let mut out = String::new();
        for m in ctx.iter().take(4) {
            if !single {
                out.push_str(&format!("{}:\n", m.title));
            }
            let mut counts: Vec<(String, usize)> = Vec::new();
            for s in &m.segments {
                if let Some(entry) = counts.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(&s.speaker)) {
                    entry.1 += 1;
                } else {
                    counts.push((s.speaker.clone(), 1));
                }
            }
            for (name, c) in counts {
                if french {
                    out.push_str(&format!("• {} ({} interventions)\n", name, c));
                } else {
                    out.push_str(&format!("• {} ({} turns)\n", name, c));
                }
            }
            out.push('\n');
        }
        let header = if french { "Participants dans ces notes :\n" } else { "People in these notes:\n" };
        return format!("{}{}\n{}", header, out.trim_end(), engine_note);
    }

    if wants_duration {
        let mut out = String::new();
        for m in ctx.iter().take(4) {
            let (w, s) = if french { ("mots", "locuteurs") } else { ("words", "speakers") };
            out.push_str(&format!(
                "• {} — {} ({} {w}, {} {s})\n",
                m.title,
                crate::model::fmt_duration_long(m.duration_secs),
                m.words(),
                m.speakers().len()
            ));
        }
        let header = if french { "Durée des réunions :\n" } else { "Meeting length:\n" };
        return format!("{}{}\n{}", header, out.trim_end(), engine_note);
    }

    // Retrieval Q&A
    let q_tokens: Vec<String> = tokens(q);
    let mut q_set: HashSet<String> = q_tokens.iter().cloned().collect();
    // crude singular/plural handling
    let extra: Vec<String> = q_tokens
        .iter()
        .map(|t| {
            if let Some(stripped) = t.strip_suffix('s') {
                stripped.to_string()
            } else {
                format!("{}s", t)
            }
        })
        .collect();
    for e in extra {
        q_set.insert(e);
    }

    let mut hits: Vec<(f32, usize, usize, String, u32, String)> = Vec::new();
    for (mi, m) in ctx.iter().enumerate() {
        for (si, seg) in m.segments.iter().enumerate() {
            let st = tokens(&seg.text);
            if st.is_empty() {
                continue;
            }
            let overlap = st.iter().filter(|w| q_set.contains(*w)).count() as f32;
            let mut score = overlap / ((st.len() as f32).sqrt());
            // Exact phrase / strong cue boost
            let tl = seg.text.to_lowercase();
            if !ql.trim().is_empty() && ql.len() > 8 && tl.contains(ql.trim_matches(|c: char| c.is_ascii_punctuation())) {
                score += 2.0;
            }
            // Speaker name mentioned in the question
            if ql.contains(&seg.speaker.to_lowercase()) {
                score += 0.9;
            }
            // Time references
            if (ql.contains("when") || ql.contains("quand")) && (tl.contains(" by ") || tl.contains(" on ") || tl.contains(" before ") || tl.contains(" today") || tl.contains(" tomorrow")) {
                score += 0.2;
            }
            if overlap > 0.0 || score > 0.0 {
                hits.push((score, mi, si, m.title.clone(), seg.start, format!("{}: {}", seg.speaker, seg.text)));
            }
        }
    }
    hits.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut chosen: Vec<&(f32, usize, usize, String, u32, String)> = Vec::new();
    let mut seen_speaker_idx: HashSet<(usize, usize)> = HashSet::new();
    for h in &hits {
        if chosen.len() >= 2 {
            break;
        }
        if seen_speaker_idx.insert((h.1, h.2)) {
            chosen.push(h);
        }
    }
    if chosen.is_empty() || (chosen[0].0 < 0.12 && q_tokens.len() > 1) {
        return if french {
            format!(
                "Je n'ai pas trouvé de passage correspondant à « {} » dans les notes sélectionnées. Vous pouvez demander un résumé, les points d'action, les décisions ou les risques.\n\n{}",
                truncate(q, 60),
                engine_note
            )
        } else {
            format!(
                "I couldn't find anything about “{}” in the selected notes. Try asking about the summary, action items, decisions, risks, or a specific speaker.\n\n{}",
                truncate(q, 60),
                engine_note
            )
        };
    }
    let mut out = String::new();
    out.push_str(if french { "D'après vos notes :\n" } else { "From your notes:\n" });
    for (_, mi, _, title, start, text) in chosen {
        out.push_str(&format!("• "));
        if ctx.len() > 1 {
            out.push_str(&format!("[{}] ", title));
        }
        out.push_str(&format!("{} ({}) — {}\n", text.split(':').next().unwrap_or("Speaker"), fmt_secs(*start), text.splitn(2, ':').nth(1).unwrap_or("").trim()));
        let _ = mi;
    }
    out.push('\n');
    out.push_str(engine_note);
    out
}

/// Build the context string sent to a local Ollama model.
pub fn build_context(ctx: &[&Meeting], max_chars: usize) -> String {
    let mut out = String::new();
    for m in ctx.iter().take(3) {
        out.push_str(&format!("### Meeting: {}\nDate: {}\nDuration: {}\n", m.title, m.date, crate::model::fmt_duration_long(m.duration_secs)));
        if let Some(sum) = &m.summary {
            out.push_str(&format!("Existing summary: {}\n", sum.overview));
        }
        out.push_str("Transcript:\n");
        for s in &m.segments {
            let line = format!("[{}] {}: {}\n", fmt_secs(s.start), s.speaker, s.text);
            if out.chars().count() + line.chars().count() > max_chars {
                out.push_str("...(truncated)\n");
                return out;
            }
            out.push_str(&line);
        }
        out.push('\n');
    }
    out
}

pub fn system_prompt() -> &'static str {
    "You are the built-in local assistant of AlloPro Écoute, an on-device noise cancellation and meeting notes app. \
Answer using only the provided meeting notes when they are relevant. Be concise and practical. \
Use short bullet points for summaries, action items, decisions and risks. \
Reply in the same language as the user's question. If the notes do not contain the answer, say so plainly. \
Never claim to send data anywhere; you are running locally on the user's computer."
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_meeting() -> Meeting {
        Meeting {
            id: 1,
            title: "Point équipe".into(),
            date: "test".into(),
            duration_secs: 90,
            source: "Transcription importée".into(),
            segments: vec![
                crate::model::Segment {
                    speaker: "Léa".into(),
                    start: 0,
                    text: "Nous avons convenu de livrer vendredi. Il faut simplifier l'écran des autorisations avant jeudi.".into(),
                },
                crate::model::Segment {
                    speaker: "Noah".into(),
                    start: 18,
                    text: "J'enverrai la liste finale avant mercredi. Je mettrai à jour l'article du centre d'aide avant mardi.".into(),
                },
                crate::model::Segment {
                    speaker: "Léa".into(),
                    start: 36,
                    text: "Un risque : les articles d'aide sont obsolètes. Nous avons décidé de reporter le calendrier.".into(),
                },
            ],
            summary: None,
        }
    }

    #[test]
    fn sentences_and_actions() {
        let m = fixture_meeting();
        let sum = summarize(&m, "medium", true, "test", "now");
        assert!(!sum.bullets.is_empty());
        assert!(!sum.action_items.is_empty());
        assert!(!sum.decisions.is_empty());
        let a = answer("What are the action items?", &[&m], "medium", true);
        assert!(a.contains("Action items"));
        let fr = answer("Résume la réunion", &[&m], "medium", true);
        assert!(fr.contains("résumé"));
    }

    #[test]
    fn french_questions_answer_in_french() {
        let m = fixture_meeting();
        let refs = [&m];
        let risks = answer("Quels sont les risques ?", &refs, "medium", true);
        assert!(risks.contains("Risques"), "{risks}");
        assert!(risks.contains("moteur intégré"), "{risks}");
        let actions = answer("Donne-moi les points d'action", &refs, "medium", true);
        assert!(actions.contains("Points d'action"), "{actions}");
        let email = answer("Rédige un email de suivi", &refs, "medium", true);
        assert!(email.contains("Objet : Suivi"), "{email}");
        let empty = answer("Résume", &[], "medium", true);
        assert!(empty.contains("Aucune note"), "{empty}");
    }

    #[test]
    fn imported_notes_yield_full_summaries() {
        let m = fixture_meeting();
        let sum = summarize(&m, "medium", true, "test", "now");
        assert!(sum.action_items.len() >= 2, "{:?}", sum.action_items);
        assert!(!sum.decisions.is_empty());
        assert!(!sum.risks.is_empty());
        let mut empty = fixture_meeting();
        empty.segments.clear();
        let sum = summarize(&empty, "medium", true, "test", "now");
        assert!(sum.overview.starts_with("Aucun contenu"));
    }

    #[test]
    fn retrieval_finds_relevant_passage() {
        let m = fixture_meeting();
        let a = answer("Et l'écran des autorisations ?", &[&m], "medium", true);
        assert!(a.contains("écran des autorisations"), "{a}");
        assert!(a.contains("D'après vos notes"), "{a}");
        let miss = answer("What is the weather on Mars?", &[&m], "medium", true);
        assert!(miss.contains("couldn't find"), "{miss}");
    }
}
