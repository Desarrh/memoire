//! Vue « fil » de l'historique : genre de chaque carte, hauteur, placement en colonnes, jours.
//! Tout ici est pur (aucun dessin) et testé.

use crate::store::{Entry, Kind};
use chrono::{Datelike, Local, NaiveDate, TimeZone};
use socle::tr;

/// Genre affiché d'une entrée (sa carte).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Genre {
    Lien,
    Commande,
    Image,
    Secret,
    Json,
    Fichier,
    Texte,
}

impl Genre {
    pub fn nom(self) -> &'static str {
        match self {
            Genre::Lien => tr!("Lien"),
            Genre::Commande => tr!("Commande"),
            Genre::Image => tr!("Image"),
            Genre::Secret => tr!("Secret"),
            Genre::Json => "JSON",
            Genre::Fichier => tr!("Fichier"),
            Genre::Texte => tr!("Texte"),
        }
    }
}

/// Premiers mots des commandes courantes (une ligne de terminal copiée).
const COMMANDES: &[&str] = &[
    "git", "cargo", "rustup", "rustc", "npm", "npx", "pnpm", "yarn", "node", "deno", "bun", "python", "python3", "py", "pip", "pip3", "uv", "cd", "ls", "dir", "cat", "echo", "rm", "del", "mv", "cp",
    "mkdir", "docker", "kubectl", "ssh", "scp", "curl", "wget", "winget", "choco", "scoop", "gh", "make", "cmake", "go", "dotnet", "java", "powershell", "pwsh", "cmd", "sudo", "apt", "brew", "ffmpeg",
    "grep", "rg", "sed", "awk", "tar", "unzip", "set", "export", "start", "code", "taskkill", "robocopy", "netsh", "ipconfig", "ping",
];

/// Une ligne de terminal : une seule ligne courte qui commence par une commande connue (ou `$ `).
pub fn est_commande(t: &str) -> bool {
    let t = t.trim();
    if t.is_empty() || t.len() > 300 || t.contains('\n') {
        return false;
    }
    if t.starts_with("$ ") || t.starts_with("> ") || t.starts_with("./") || t.starts_with(".\\") || t.starts_with("PS ") {
        return true;
    }
    let premier = t.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    // un seul mot (« git ») est un mot, pas une commande
    t.contains(' ') && COMMANDES.contains(&premier.as_str())
}

/// Objet ou tableau JSON valide (lecture complète seulement sous 16 Ko).
pub fn est_json(t: &str) -> bool {
    let t = t.trim();
    let crochets = (t.starts_with('{') && t.ends_with('}')) || (t.starts_with('[') && t.ends_with(']'));
    if !crochets || t.len() < 2 {
        return false;
    }
    t.len() > 16 * 1024 || serde_json::from_str::<serde_json::Value>(t).is_ok()
}

pub fn genre(e: &Entry) -> Genre {
    match e.kind {
        Kind::Image => Genre::Image,
        Kind::Files => Genre::Fichier,
        Kind::Text if e.secret => Genre::Secret,
        Kind::Text if crate::app::is_link(&e.text) => Genre::Lien,
        Kind::Text if est_json(&e.text) => Genre::Json,
        Kind::Text if est_commande(&e.text) => Genre::Commande,
        Kind::Text => Genre::Texte,
    }
}

/// Hauteur d'une carte (points), connue sans mise en page du texte : le placement en colonnes
/// se calcule pour des milliers d'entrées sans rien dessiner.
pub fn hauteur(g: Genre, e: &Entry) -> f32 {
    match g {
        Genre::Image => 196.0,
        Genre::Lien => 124.0,
        Genre::Json => 132.0,
        Genre::Texte if e.text.len() > 60 || e.text.trim().contains('\n') => 120.0,
        _ => 88.0,
    }
}

/// Place des cartes de hauteurs données dans `n` colonnes (chacune dans la plus courte, dans
/// l'ordre) : position (colonne, y) de chaque carte, et hauteur totale.
pub fn colonnes(hauteurs: &[f32], n: usize, ecart: f32) -> (Vec<(usize, f32)>, f32) {
    let n = n.max(1);
    let mut bas = vec![0.0f32; n];
    let mut pos = Vec::with_capacity(hauteurs.len());
    for &h in hauteurs {
        let c = (0..n).min_by(|&a, &b| bas[a].total_cmp(&bas[b])).unwrap_or(0);
        pos.push((c, bas[c]));
        bas[c] += h + ecart;
    }
    let total = bas.iter().copied().fold(0.0, f32::max) - if hauteurs.is_empty() { 0.0 } else { ecart };
    (pos, total.max(0.0))
}

/// Jour local d'un instant Unix.
pub fn jour(t: i64) -> NaiveDate {
    Local.timestamp_opt(t, 0).earliest().map(|d| d.date_naive()).unwrap_or_default()
}

/// Début (minuit local, instant Unix) d'un jour.
pub fn debut(d: NaiveDate) -> i64 {
    d.and_hms_opt(0, 0, 0).and_then(|n| Local.from_local_datetime(&n).earliest()).map(|d| d.timestamp()).unwrap_or(0)
}

/// Jours qui ont des entrées, du plus récent au plus ancien, avec leur nombre d'entrées.
/// `entrees` est trié par dernière utilisation décroissante : un seul calcul de date par jour.
pub fn jours(entrees: &[Entry]) -> Vec<(NaiveDate, usize)> {
    let mut v: Vec<(NaiveDate, usize)> = Vec::new();
    let mut borne = i64::MAX; // début du jour en cours
    for e in entrees {
        if e.t < borne || v.is_empty() {
            let j = jour(e.t);
            if v.last().is_some_and(|(d, _)| *d == j) {
                v.last_mut().unwrap().1 += 1;
            } else {
                v.push((j, 1));
            }
            borne = debut(j);
        } else if let Some(l) = v.last_mut() {
            l.1 += 1;
        }
    }
    v
}

fn nom_jour(d: NaiveDate) -> &'static str {
    [tr!("lundi"), tr!("mardi"), tr!("mercredi"), tr!("jeudi"), tr!("vendredi"), tr!("samedi"), tr!("dimanche")][d.weekday().num_days_from_monday() as usize]
}

fn jour_court(d: NaiveDate) -> &'static str {
    [tr!("lun."), tr!("mar."), tr!("mer."), tr!("jeu."), tr!("ven."), tr!("sam."), tr!("dim.")][d.weekday().num_days_from_monday() as usize]
}

fn nom_mois(d: NaiveDate) -> &'static str {
    [
        tr!("janvier"),
        tr!("février"),
        tr!("mars"),
        tr!("avril"),
        tr!("mai"),
        tr!("juin"),
        tr!("juillet"),
        tr!("août"),
        tr!("septembre"),
        tr!("octobre"),
        tr!("novembre"),
        tr!("décembre"),
    ][d.month0() as usize]
}

/// « jeudi 11 décembre » (« jeudi 11 décembre 2025 » une autre année).
pub fn date_longue(d: NaiveDate, auj: NaiveDate) -> String {
    let s = tr!("{jour} {n} {mois}", jour = nom_jour(d), n = d.day(), mois = nom_mois(d));
    if d.year() == auj.year() { s } else { format!("{s} {}", d.year()) }
}

/// En-tête d'un jour : « Aujourd'hui · jeudi 11 décembre », « Hier · … », « Mardi 9 décembre ».
pub fn titre_jour(d: NaiveDate, auj: NaiveDate) -> String {
    let l = date_longue(d, auj);
    if d == auj {
        tr!("Aujourd'hui · {date}", date = l)
    } else if auj.pred_opt() == Some(d) {
        tr!("Hier · {date}", date = l)
    } else {
        majuscule(&l)
    }
}

/// Pastille d'un jour récent : « Aujourd'hui », « Hier », « mar. 9 ».
pub fn jour_pastille(d: NaiveDate, auj: NaiveDate) -> String {
    if d == auj {
        tr!("Aujourd'hui").into()
    } else if auj.pred_opt() == Some(d) {
        tr!("Hier").into()
    } else {
        tr!("{jour} {n}", jour = jour_court(d), n = d.day())
    }
}

pub fn majuscule(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Domaine d'un lien (sans « www. »).
pub fn domaine(url: &str) -> &str {
    let u = url.trim();
    let u = u.split_once("://").map_or(u, |(_, r)| r);
    let u = u.strip_prefix("mailto:").unwrap_or(u);
    let u = u.split(['/', '?', '#']).next().unwrap_or(u);
    u.strip_prefix("www.").unwrap_or(u)
}

/// Les premières lignes d'un JSON pour la carte (indenté s'il tient sur une ligne).
pub fn json_lignes(t: &str, n: usize) -> Vec<String> {
    let t = t.trim();
    let joli;
    let src = if t.contains('\n') || t.len() > 16 * 1024 {
        t
    } else {
        joli = serde_json::from_str::<serde_json::Value>(t).ok().and_then(|v| serde_json::to_string_pretty(&v).ok()).unwrap_or_else(|| t.to_string());
        &joli
    };
    src.lines().take(n).map(|l| l.chars().take(120).collect()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn txt(s: &str) -> Entry {
        Entry { text: s.into(), ..Default::default() }
    }

    #[test]
    fn genres() {
        assert_eq!(genre(&txt("https://doc.rust-lang.org/book/")), Genre::Lien);
        assert_eq!(genre(&txt("git push origin habillage")), Genre::Commande);
        assert_eq!(genre(&txt("$ ls -la")), Genre::Commande);
        assert_eq!(genre(&txt("git")), Genre::Texte, "un mot seul n'est pas une commande");
        assert_eq!(genre(&txt("cd est une commande\net ceci un texte")), Genre::Texte);
        assert_eq!(genre(&txt("{\"id\": 42, \"statut\": \"ok\"}")), Genre::Json);
        assert_eq!(genre(&txt("{pas du json}")), Genre::Texte);
        assert_eq!(genre(&Entry { secret: true, ..txt("ghp_abc") }), Genre::Secret);
        assert_eq!(genre(&Entry { kind: Kind::Image, ..Default::default() }), Genre::Image);
        assert_eq!(genre(&Entry { kind: Kind::Files, ..txt("C:\\a.pdf") }), Genre::Fichier);
    }

    #[test]
    fn colonnes_equilibrees() {
        let (pos, total) = colonnes(&[100.0, 50.0, 50.0, 50.0], 2, 10.0);
        assert_eq!(pos, vec![(0, 0.0), (1, 0.0), (1, 60.0), (0, 110.0)]);
        assert_eq!(total, 160.0);
        assert_eq!(colonnes(&[], 3, 10.0).1, 0.0);
    }

    #[test]
    fn jours_groupes() {
        let auj = Local::now().date_naive();
        let hier = auj.pred_opt().unwrap();
        let t0 = debut(auj) + 3600;
        let t1 = debut(hier) + 7200;
        let es: Vec<Entry> = [t0 + 50, t0 + 10, t0, t1 + 5, t1].iter().map(|&t| Entry { t, ..Default::default() }).collect();
        assert_eq!(jours(&es), vec![(auj, 3), (hier, 2)]);
        assert!(titre_jour(auj, auj).contains(" · "));
        assert_eq!(jour(debut(hier)), hier);
    }

    #[test]
    fn domaines() {
        assert_eq!(domaine("https://www.exemple.fr/a?b"), "exemple.fr");
        assert_eq!(domaine("mailto:moi@exemple.fr"), "moi@exemple.fr");
        assert_eq!(json_lignes("{\"a\":1,\"b\":2}", 4), vec!["{", "  \"a\": 1,", "  \"b\": 2", "}"]);
    }
}
