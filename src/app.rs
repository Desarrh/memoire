//! Interface : fenêtre d'historique (fil du jour en cartes, recherche floue, aperçu en grand,
//! épingles) et éditeur de capture. Le dessin du fil est dans `app/fil.rs`.

mod fil;

use crate::annotate::{self, Mark, Tool};
use crate::capture::Shot;
use crate::cartes::{self, Genre};
use chrono::NaiveDate;
use crate::clip::{self, Data};
use crate::store::{self, Entry, Kind, Store};
use crate::{secrets, transform};
use egui::{Color32, Key, Modifiers, Rect, Sense, Stroke, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use socle::icons::{self, Icon, Look};
use socle::theme::{self, Habillage, ModeTheme, Palette, taille};
use socle::tr;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub raccourci_historique: String,
    pub raccourci_secours: String,
    pub raccourci_capture: String,
    /// exe (« code.exe ») au premier plan desquels le raccourci d'historique est laissé à l'app
    pub laisser_raccourci: Vec<String>,
    /// exe dont les copies ne sont jamais gardées
    pub apps_exclues: Vec<String>,
    pub jours_texte: i64,
    pub jours_images: i64,
    pub limite_mo: u64,
    pub demarrage_windows: bool,
    pub effacer_secrets_30s: bool,
    pub ocr: bool,
    /// ancien choix clair / sombre (avant 0.4.1) : lu une fois, devient `apparence.theme`
    #[serde(skip_serializing)]
    pub sombre: Option<bool>,
    pub dossier_captures: Option<String>,
    /// ancien comportement : la fenêtre se ferme après une copie
    pub fermer_apres_copie: bool,
    /// comme Win+V : la fenêtre se ferme quand on clique ailleurs (faux : elle reste ouverte
    /// jusqu'à Échap ou au raccourci)
    pub fermer_perte_focus: bool,
    /// « fr », « en », ou vide = langue de Windows
    pub langue: String,
    /// fond (uni par défaut), accent, animations
    pub apparence: socle::theme::Apparence,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            raccourci_historique: "Alt+V".into(),
            raccourci_secours: "Ctrl+Maj+V".into(),
            raccourci_capture: "Ctrl+Maj+S".into(),
            laisser_raccourci: Vec::new(),
            apps_exclues: Vec::new(),
            jours_texte: 183,
            jours_images: 92,
            limite_mo: 2048,
            demarrage_windows: true,
            effacer_secrets_30s: true,
            ocr: true,
            sombre: None,
            dossier_captures: None,
            fermer_apres_copie: false,
            fermer_perte_focus: false,
            langue: String::new(),
            apparence: Default::default(),
        }
    }
}

/// Travail de fond terminé (renvoyé par les threads).
pub enum Job {
    Saved(u64, u64),
    Ocr(u64, String),
    Preview(u64, Vec<u8>, u32, u32),
    Thumb(u64, Vec<u8>, u32, u32),
    Shot(Option<Shot>),
    Info(String, bool),
}

pub type Wake = Arc<dyn Fn(Job) + Send + Sync>;

/// Ce que la boucle principale doit faire après une image.
#[derive(Default)]
pub struct Out {
    pub hide: bool,
    pub quit: bool,
    pub capture: bool,
    pub resize: Option<Vec2>,
    /// glisser-déposer à lancer : texte et/ou fichiers
    pub drag: Option<(Option<String>, Vec<PathBuf>)>,
    /// fenêtre toujours au premier plan (et plus fermée quand elle perd le focus)
    pub topmost: Option<bool>,
}

struct Editor {
    base: Vec<u8>,
    w: u32,
    h: u32,
    marks: Vec<Mark>,
    tool: Tool,
    drag: Option<(f32, f32)>,
    tex: egui::TextureHandle,
}

/// Nom de l'appli pour cette session (réglages `%APPDATA%\<nom>`, données `%LOCALAPPDATA%\<nom>`,
/// crash, instance unique) : « Clip », ou « Memoire » tant que l'ancienne instance tourne ou que la
/// copie a échoué. Jamais les dossiers de l'utilisateur en mode test (sauf essai de migration
/// `SOCLE_RENOMMAGE=1`, avec `APPDATA`/`LOCALAPPDATA` de bac à sable).
pub static NOM: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();

pub fn nom_reglages() -> &'static str {
    NOM.get_or_init(|| resoudre_nom(false))
}

/// `cli` : commandes sans fenêtre (Bilan, Lanceur) : pas d'attente, l'ancien nom tant qu'une
/// instance « Memoire » tourne (elle tient le journal ouvert).
pub fn resoudre_nom(cli: bool) -> &'static str {
    if socle::testmode::enabled() && std::env::var_os("SOCLE_RENOMMAGE").is_none() {
        return "ClipTest";
    }
    if cli && socle::instance::tourne("Memoire") {
        return "Memoire";
    }
    socle::instance::renommage("Memoire", "Clip")
}

const PRIVATE: [&str; 8] = ["inprivate", "navigation privée", "private browsing", "incognito", "(private)", "fenêtre privée", "mode privé", "private window"];
fn filters() -> [&'static str; 6] {
    [tr!("Tout"), tr!("Texte"), tr!("Liens"), tr!("Images"), tr!("Fichiers"), tr!("Épinglés")]
}

/// Origine affichée : « Capture » est enregistré tel quel dans l'historique, le reste est un nom d'exe.
fn src_label(src: &str) -> &str {
    match src {
        "" => "?",
        "Capture" => tr!("Capture"),
        s => s,
    }
}

/// Lien web ou adresse : un seul mot qui commence comme une URL.
pub fn is_link(t: &str) -> bool {
    let t = t.trim();
    let l = t.to_ascii_lowercase();
    !t.is_empty() && !t.contains(char::is_whitespace) && (l.starts_with("http://") || l.starts_with("https://") || l.starts_with("www.") || l.starts_with("mailto:") || l.starts_with("ftp://"))
}

pub struct App {
    /// couleurs de l'image en cours (verre translucide sur un fond d'image)
    pub pal: Palette,
    /// mêmes couleurs, opaques : fenêtres flottantes (aperçu, palette, Apparence)
    opaque: Palette,
    pub hab: Habillage,
    hab_vu: Option<(Palette, Color32)>,
    /// jour affiché (`None` = aujourd'hui, suit minuit)
    jour_vu: Option<NaiveDate>,
    /// jours qui ont des entrées (récents d'abord) et leur nombre, avec (génération, aujourd'hui)
    jours: Vec<(NaiveDate, usize)>,
    jours_cle: (u64, NaiveDate),
    /// pour chaque résultat : genre, hauteur de carte, jour, position dans `store.entries`
    infos: Vec<(Genre, f32, NaiveDate, usize)>,
    /// sections (jour, début, fin) dans `results`
    sections: Vec<(NaiveDate, usize, usize)>,
    /// nombre d'entrées par filtre dans la portée affichée (jour ou recherche)
    comptes: [usize; 6],
    /// aperçu en grand de l'entrée choisie
    detail: bool,
    /// fenêtre « Apparence » ouverte
    apparence: bool,
    /// raccourcis globaux suspendus : un raccourci est en cours de saisie dans les réglages
    suspendu: bool,
    /// scène de test (`MEMOIRE_SCENE`, mode test seulement) déjà appliquée
    scene: bool,
    pub s: Settings,
    saver: socle::settings::Saver,
    pub store: Option<Store>,
    dir: PathBuf,
    index: socle::fuzzy::Index,
    index_ids: Vec<u64>,
    index_gen: u64,
    query: String,
    results: Vec<u64>,
    results_key: (String, usize, u64, NaiveDate, NaiveDate),
    sel: usize,
    /// multi-sélection (Ctrl+clic, Maj+clic), dans l'ordre du clic
    multi: Vec<u64>,
    pub on_top: bool,
    filter: usize,
    revealed: HashSet<u64>,
    toasts: socle::ui::Toasts,
    /// pour créer les textures, même avant la première image (démarrage caché)
    ctx: egui::Context,
    palette: socle::ui::Palette,
    help: bool,
    preview: Option<(u64, egui::TextureHandle)>,
    preview_wanted: u64,
    thumbs: std::collections::HashMap<u64, Option<egui::TextureHandle>>,
    thumb_tx: std::sync::mpsc::Sender<u64>,
    /// lignes dessinées à la dernière image (tests)
    pub rows: Vec<Rect>,
    editor: Option<Editor>,
    pub hwnd: isize,
    wake: Wake,
    ocr_tx: std::sync::mpsc::Sender<(u64, Option<(Vec<u8>, u32, u32)>)>,
    pub paused: bool,
    focus_search: bool,
    scroll_to_sel: bool,
    pub out: Out,
}

fn now() -> i64 {
    store::now()
}

impl App {
    pub fn new(ctx: &egui::Context, mut s: Settings, dir: PathBuf, wake: Wake) -> Self {
        theme::install_fonts_with(ctx, theme::FontOptions { bold: true, ..Default::default() });
        theme::install_display(ctx);
        let ancien = s.sombre.take();
        if let Some(d) = ancien {
            s.apparence.theme.get_or_insert(if d { ModeTheme::Sombre } else { ModeTheme::Clair });
        }
        // le thème (sombre, clair ou comme Windows, suivi en direct) est décidé par l'habillage
        let mut hab = Habillage::new(ctx, theme::identite::MEMOIRE, s.apparence.clone(), theme::system_dark(ctx));
        hab.set_dossier_cache(nom_reglages());
        if socle::testmode::enabled() {
            // thèmes partagés et niveau du Centre : jamais ceux de l'utilisateur (règle n° 0)
            let t = std::env::temp_dir().join("ClipTest");
            hab.set_dossier_socle(t.join("Socle"));
            hab.set_fichier_centre(std::env::var_os("MEMOIRE_CENTRE").map_or_else(|| t.join("niveau-ecran.txt"), Into::into));
        }
        let pal = *hab.palette();
        let mut toasts = socle::ui::Toasts::default();
        let store = match Store::open(&dir) {
            Ok(mut st) => {
                st.prune(s.jours_texte, s.jours_images, s.limite_mo << 20);
                Some(st)
            }
            Err(e) => {
                toasts.error(tr!("Historique illisible : {e}", e = e));
                None
            }
        };
        let ocr_tx = spawn_worker(&dir, wake.clone(), s.ocr);
        let dir2 = dir.clone();
        // fichiers temporaires des glisser-déposer de la session précédente
        let _ = std::fs::remove_dir_all(dir.join("glisser"));
        let auj = chrono::Local::now().date_naive();
        let mut a = App {
            pal,
            opaque: pal,
            hab,
            hab_vu: None,
            jour_vu: None,
            jours: Vec::new(),
            jours_cle: (u64::MAX, auj),
            infos: Vec::new(),
            sections: Vec::new(),
            comptes: [0; 6],
            detail: false,
            apparence: false,
            suspendu: false,
            scene: false,
            s,
            saver: socle::settings::Saver::debounced(std::time::Duration::from_millis(300), std::time::Duration::from_secs(2)),
            store,
            dir,
            index: socle::fuzzy::Index::new(),
            index_ids: Vec::new(),
            index_gen: 0,
            query: String::new(),
            results: Vec::new(),
            results_key: (String::new(), usize::MAX, 0, auj, auj),
            sel: 0,
            multi: Vec::new(),
            on_top: false,
            filter: 0,
            revealed: HashSet::new(),
            toasts,
            ctx: ctx.clone(),
            palette: socle::ui::Palette::default(),
            help: false,
            preview: None,
            preview_wanted: 0,
            thumbs: Default::default(),
            thumb_tx: spawn_thumbs(&dir2, wake.clone()),
            rows: Vec::new(),
            editor: None,
            hwnd: 0,
            wake,
            ocr_tx,
            paused: false,
            focus_search: true,
            scroll_to_sel: false,
            out: Out::default(),
        };
        a.couleurs(ctx);
        if ancien.is_some() {
            a.saver.touch(); // le fichier de réglages perd l'ancien champ `sombre`
        }
        // images dont le texte n'a pas encore été lu (app fermée pendant l'OCR)
        if a.s.ocr {
            if let Some(st) = &a.store {
                for e in st.entries.iter().filter(|e| e.kind == Kind::Image && !e.ocr_done).take(200) {
                    let _ = a.ocr_tx.send((e.id, None));
                }
            }
        }
        a
    }

    pub fn toast(&mut self, msg: impl Into<String>, err: bool) {
        if err { self.toasts.error(msg) } else { self.toasts.info(msg) }
    }

    pub fn save_settings(&mut self) {
        let _ = self.saver.flush(nom_reglages(), &self.s);
    }

    /// La fenêtre vient d'être (ré)affichée pour l'historique.
    pub fn on_show(&mut self) {
        self.query.clear();
        self.sel = 0;
        self.multi.clear();
        self.filter = 0;
        self.revealed.clear();
        self.focus_search = true;
        self.scroll_to_sel = true;
        self.jour_vu = None;
        self.detail = false;
        self.apparence = false;
    }

    /// La fenêtre se cache en perdant le focus : seulement si l'option est choisie, et jamais au
    /// premier plan ni pendant que les réglages sont ouverts (on va chercher une image dans
    /// l'explorateur pour la glisser).
    pub fn ferme_au_focus(&self) -> bool {
        self.s.fermer_perte_focus && !self.on_top && !self.apparence
    }

    /// Couleurs de Mémoire à partir de celles de l'habillage : sombre chaud (brun nuit) au lieu
    /// du bleu nuit du socle, crème en clair ; verre translucide sur un fond d'image.
    fn couleurs(&mut self, ctx: &egui::Context) {
        let hp = *self.hab.palette();
        let vu = ctx.global_style().visuals.window_fill;
        if self.hab_vu.is_some_and(|(p, w)| p == hp && w == vu) {
            return;
        }
        let sombre = self.hab.sombre();
        let mut o = self.hab.palette_base();
        o.accent = hp.accent;
        o.on_accent = hp.on_accent;
        if sombre {
            o = chaud(o);
        }
        o.sel_bg = theme::blend(o.surface, o.accent, if sombre { 0.30 } else { 0.22 });
        // fenêtres par-dessus (Réglages, palette, aperçu) : opaques, aux tons de Mémoire
        o.popup = o.surface;
        self.opaque = o;
        self.pal = if self.hab.avec_image() {
            // surfaces translucides de l'habillage, mais aux tons de Mémoire (brun chaud en sombre)
            let mut h = hp;
            let a = |c: Color32, o: Color32| o.gamma_multiply(c.a() as f32 / 255.0);
            (h.surface, h.side, h.chrome, h.code) = (a(hp.surface, o.surface), a(hp.side, o.side), a(hp.chrome, o.chrome), a(hp.code, o.code));
            (h.text, h.muted, h.popup) = (o.text, o.muted, o.popup);
            h
        } else {
            o
        };
        theme::apply(ctx, &o);
        // curseur fixe : un curseur qui clignote redessine la fenêtre deux fois par seconde
        ctx.all_styles_mut(|s| s.visuals.text_cursor.blink = false);
        if self.hab.avec_image() {
            ctx.all_styles_mut(|s| s.visuals.panel_fill = Color32::TRANSPARENT);
        }
        self.hab_vu = Some((hp, ctx.global_style().visuals.window_fill));
    }

    pub fn editing(&self) -> bool {
        self.editor.is_some()
    }

    // ---------- arrivées ----------

    pub fn on_copied(&mut self, c: clip::Copied) {
        if self.paused {
            return;
        }
        let title = c.title.to_lowercase();
        if PRIVATE.iter().any(|p| title.contains(p)) || self.s.apps_exclues.iter().any(|x| x.eq_ignore_ascii_case(&c.src)) {
            return;
        }
        let Some(st) = self.store.as_mut() else { return };
        let t = now();
        let mut e = Entry { t, created: t, src: c.src, ..Default::default() };
        let mut image = None;
        match c.data {
            Data::Text(mut s) => {
                if s.len() > store::MAX_TEXT {
                    let mut n = store::MAX_TEXT;
                    while !s.is_char_boundary(n) {
                        n -= 1;
                    }
                    s.truncate(n);
                }
                e.secret = secrets::is_secret(&s);
                e.hash = store::hash(s.as_bytes());
                e.size = s.len() as u64;
                e.text = s;
            }
            Data::Files(v) => {
                e.kind = Kind::Files;
                e.text = v.join("\n");
                e.hash = store::hash(e.text.as_bytes());
                e.size = e.text.len() as u64;
            }
            Data::Image { rgba, w, h } => {
                e.kind = Kind::Image;
                e.w = w;
                e.h = h;
                e.hash = store::hash(&rgba) ^ ((w as u64) << 32 | h as u64);
                image = Some((rgba, w, h));
            }
        }
        let secret = e.secret;
        let (id, new) = st.add(e);
        if new && !secret {
            store::count(&self.dir, false);
        }
        if secret && self.s.effacer_secrets_30s {
            crate::watch::post(crate::watch::WM_CLEAR_LATER, clip::seq() as usize);
        }
        if let (true, Some(img)) = (new, image) {
            let _ = self.ocr_tx.send((id, Some(img)));
        }
    }

    pub fn on_job(&mut self, j: Job) {
        match j {
            Job::Saved(id, size) => {
                if let Some(st) = self.store.as_mut() {
                    st.update(id, false, |e| e.size = size);
                }
            }
            Job::Ocr(id, text) => {
                if let Some(st) = self.store.as_mut() {
                    st.update(id, false, |e| {
                        e.text = text;
                        e.ocr_done = true;
                    });
                }
            }
            Job::Thumb(id, rgba, w, h) => {
                let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                self.thumbs.insert(id, Some(self.ctx.load_texture("miniature", img, egui::TextureOptions::LINEAR)));
            }
            Job::Preview(id, rgba, w, h) => {
                if id == self.preview_wanted {
                    let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                    self.preview = Some((id, self.ctx.load_texture("apercu", img, egui::TextureOptions::LINEAR)));
                }
            }
            Job::Shot(Some(shot)) => self.open_editor(shot),
            // annulée : la fenêtre est déjà cachée (un `hide` en attente refermerait la prochaine ouverture)
            Job::Shot(None) => {}
            Job::Info(m, err) => self.toast(m, err),
        }
    }

    fn open_editor(&mut self, shot: Shot) {
        let img = egui::ColorImage::from_rgba_unmultiplied([shot.w as usize, shot.h as usize], &shot.rgba);
        let tex = self.ctx.load_texture("capture", img, egui::TextureOptions::LINEAR);
        // fenêtre à la taille de l'image (bornée par la boucle principale à l'écran)
        self.out.resize = Some(vec2(shot.w as f32, shot.h as f32));
        self.editor = Some(Editor { base: shot.rgba, w: shot.w, h: shot.h, marks: Vec::new(), tool: Tool::Arrow, drag: None, tex });
    }

    // ---------- index et résultats ----------

    pub fn search_text(e: &Entry) -> String {
        let cut = |s: &str| s.chars().take(2000).collect::<String>();
        match e.kind {
            _ if e.secret => format!("secret {}", e.src),
            Kind::Text => format!("{} {}", cut(&e.text), e.src),
            Kind::Image => format!("image {} {}", cut(&e.text), e.src),
            Kind::Files => format!("fichier file {} {}", cut(&e.text), e.src),
        }
    }

    fn refresh(&mut self) {
        let Some(st) = &self.store else { return };
        let auj = chrono::Local::now().date_naive();
        if self.jours_cle != (st.generation, auj) {
            self.jours = cartes::jours(&st.entries);
            self.jours_cle = (st.generation, auj);
        }
        if self.index_gen != st.generation {
            self.index_gen = st.generation;
            let mut idx = socle::fuzzy::Index::new();
            self.index_ids.clear();
            for (i, e) in st.entries.iter().enumerate() {
                // les plus récentes d'abord à score égal
                let boost = if e.pinned { 40 } else { 0 } + (20 - (i / 500).min(20) as i32);
                idx.push(&Self::search_text(e), boost);
                self.index_ids.push(e.id);
            }
            self.index = idx;
        }
        let jour = self.jour_vu.unwrap_or(auj);
        let key = (self.query.clone(), self.filter, st.generation, jour, auj);
        if key == self.results_key {
            return;
        }
        let was = self.results.get(self.sel).copied();
        let garde = |f: usize, e: &Entry| match f {
            1 => e.kind == Kind::Text,
            2 => e.kind == Kind::Text && !e.secret && is_link(&e.text),
            3 => e.kind == Kind::Image,
            4 => e.kind == Kind::Files,
            5 => e.pinned,
            _ => true,
        };
        // portée : la recherche porte sur tout l'historique, sinon le jour affiché ;
        // « Épinglés » montre toutes les épingles, quel que soit leur jour
        let cherche = !self.query.trim().is_empty();
        let portee: Vec<usize> = if cherche {
            // positions dans `entries` (l'index suit leur ordre à cette génération)
            self.index.search(&self.query, self.index_ids.len()).into_iter().map(|h| h.index).filter(|&i| i < st.entries.len()).collect()
        } else {
            let (a, b) = (cartes::debut(jour), jour.succ_opt().map_or(i64::MAX, cartes::debut));
            (0..st.entries.len()).filter(|&i| (a..b).contains(&st.entries[i].t)).collect()
        };
        let mut comptes = [0usize; 6];
        for &i in &portee {
            for (f, c) in comptes.iter_mut().enumerate() {
                *c += garde(f, &st.entries[i]) as usize;
            }
        }
        let tous_epingles = !cherche && self.filter == 5;
        if !cherche {
            comptes[5] = st.entries.iter().filter(|e| e.pinned).count();
        }
        let choisis: Vec<usize> = if tous_epingles {
            (0..st.entries.len()).filter(|&i| st.entries[i].pinned).collect()
        } else {
            portee.into_iter().filter(|&i| garde(self.filter, &st.entries[i])).take(if cherche { 500 } else { usize::MAX }).collect()
        };
        // regroupés par jour (récents d'abord) ; dans un jour, l'ordre de la recherche est gardé
        let mut v: Vec<(NaiveDate, usize)> = choisis.into_iter().map(|i| (cartes::jour(st.entries[i].t), i)).collect();
        v.sort_by(|a, b| b.0.cmp(&a.0));
        self.results = v.iter().map(|&(_, i)| st.entries[i].id).collect();
        self.infos = v
            .iter()
            .map(|&(d, i)| {
                let e = &st.entries[i];
                let g = cartes::genre(e);
                (g, cartes::hauteur(g, e), d, i)
            })
            .collect();
        self.sections.clear();
        for (k, &(d, _)) in v.iter().enumerate() {
            match self.sections.last_mut() {
                Some(s) if s.0 == d => s.2 = k + 1,
                _ => self.sections.push((d, k, k + 1)),
            }
        }
        self.comptes = comptes;
        if self.results_key.0 != self.query || self.results_key.1 != self.filter || self.results_key.3 != jour {
            self.sel = 0;
            self.multi.clear();
            self.scroll_to_sel = true;
        } else if let Some(i) = was.and_then(|id| self.results.iter().position(|x| *x == id)) {
            // sinon Entrée ou Suppr viseraient l'entrée voisine
            self.scroll_to_sel |= i != self.sel;
            self.sel = i;
        }
        self.sel = self.sel.min(self.results.len().saturating_sub(1));
        self.results_key = key;
    }

    /// Jour précédent (`plus_ancien`) ou suivant qui a des entrées ; après le plus récent : aujourd'hui.
    fn changer_jour(&mut self, plus_ancien: bool) {
        let auj = chrono::Local::now().date_naive();
        let cur = self.jour_vu.unwrap_or(auj);
        let cible = if plus_ancien { self.jours.iter().map(|d| d.0).find(|d| *d < cur) } else { self.jours.iter().rev().map(|d| d.0).find(|d| *d > cur) };
        match cible {
            Some(d) => self.jour_vu = (d != auj).then_some(d),
            None if !plus_ancien => self.jour_vu = None,
            None => {}
        }
    }

    fn selected(&self) -> Option<&Entry> {
        let id = *self.results.get(self.sel)?;
        self.store.as_ref()?.get(id)
    }

    // ---------- actions ----------

    fn copy_entry(&mut self, id: u64, tf: Option<transform::Transform>) {
        let Some(st) = self.store.as_ref() else { return };
        let Some(e) = st.get(id).cloned() else { return };
        let data = match e.kind {
            Kind::Text => match tf {
                Some(t) => match transform::apply(t, &e.text) {
                    Ok(s) => Data::Text(s),
                    Err(m) => return self.toast(m, true),
                },
                None => Data::Text(e.text.clone()),
            },
            Kind::Files => Data::Files(e.text.lines().map(String::from).collect()),
            Kind::Image => match st.load_image(id) {
                Ok((rgba, w, h)) => Data::Image { rgba, w, h },
                Err(m) => return self.toast(m, true),
            },
        };
        match clip::write(self.hwnd as _, &data, e.secret) {
            Ok(()) => {
                if let Some(st) = self.store.as_mut() {
                    st.update(id, true, |_| {});
                }
                if e.secret && self.s.effacer_secrets_30s {
                    crate::watch::post(crate::watch::WM_CLEAR_LATER, clip::seq() as usize);
                }
                self.copied();
            }
            Err(m) => self.toast(m, true),
        }
    }

    fn copied(&mut self) {
        if self.s.fermer_apres_copie && !self.on_top {
            self.out.hide = true;
        } else {
            self.toast(tr!("Copié"), false);
        }
    }

    /// Entrées visées : la multi-sélection si elle existe, sinon l'entrée choisie.
    fn targets(&self) -> Vec<u64> {
        if self.multi.is_empty() { self.results.get(self.sel).copied().into_iter().collect() } else { self.multi.clone() }
    }

    /// Image en PNG lisible par les autres apps : `<données>\glisser\<id>\Capture … .png` (vidé au démarrage).
    fn export_png(&self, e: &Entry) -> Result<PathBuf, String> {
        let dir = self.dir.join("glisser").join(e.id.to_string());
        let when = chrono::DateTime::from_timestamp(e.created, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d %H.%M.%S").to_string()).unwrap_or_default();
        let p = dir.join(format!("{} {when}.png", if e.src == "Capture" { tr!("Capture") } else { tr!("Image") }));
        if p.exists() {
            return Ok(p);
        }
        let (rgba, w, h) = self.store.as_ref().ok_or(tr!("historique fermé"))?.load_image(e.id)?;
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        image::save_buffer(&p, &rgba, w, h, image::ColorType::Rgba8).map_err(|e| e.to_string())?;
        Ok(p)
    }

    /// Texte fusionné et fichiers (images exportées en PNG) des entrées données.
    fn gather(&self, ids: &[u64]) -> Result<(Option<String>, Vec<PathBuf>), String> {
        let Some(st) = self.store.as_ref() else { return Err(tr!("historique fermé").into()) };
        let (mut texts, mut files) = (Vec::new(), Vec::new());
        for id in ids {
            let Some(e) = st.get(*id) else { continue };
            match e.kind {
                Kind::Text => texts.push(e.text.clone()),
                Kind::Files => files.extend(e.text.lines().map(PathBuf::from)),
                Kind::Image => files.push(self.export_png(e)?),
            }
        }
        Ok(((!texts.is_empty()).then(|| texts.join("\n")), files))
    }

    /// Copie plusieurs entrées : textes fusionnés (une ligne entre chaque), ou fichiers si images/fichiers.
    fn copy_many(&mut self, ids: &[u64]) {
        if ids.len() == 1 {
            return self.copy_entry(ids[0], None);
        }
        let (text, files) = match self.gather(ids) {
            Ok(v) => v,
            Err(m) => return self.toast(m, true),
        };
        let data = match (text, files.is_empty()) {
            (Some(t), true) => Data::Text(t),
            (_, false) => Data::Files(files.iter().map(|p| p.to_string_lossy().into_owned()).collect()),
            (None, true) => return,
        };
        let secret = self.store.as_ref().is_some_and(|st| ids.iter().any(|i| st.get(*i).is_some_and(|e| e.secret)));
        match clip::write(self.hwnd as _, &data, secret) {
            Ok(()) => {
                if secret && self.s.effacer_secrets_30s {
                    crate::watch::post(crate::watch::WM_CLEAR_LATER, clip::seq() as usize);
                }
                self.copied();
            }
            Err(m) => self.toast(m, true),
        }
    }

    fn start_drag(&mut self, ids: &[u64]) {
        match self.gather(ids) {
            Ok((text, files)) if text.is_some() || !files.is_empty() => self.out.drag = Some((text, files)),
            Ok(_) => {}
            Err(m) => self.toast(m, true),
        }
    }

    /// Annoter une image de l'historique : elle s'ouvre dans l'éditeur de capture.
    fn annoter(&mut self, id: u64) {
        let Some(st) = self.store.as_ref() else { return };
        match st.load_image(id) {
            Ok((rgba, w, h)) => {
                self.detail = false;
                self.open_editor(Shot { rgba, w, h });
            }
            Err(m) => self.toast(m, true),
        }
    }

    /// Fichier lié à l'entrée : capture enregistrée, premier fichier copié.
    fn file_of(e: &Entry) -> Option<PathBuf> {
        match e.kind {
            Kind::Image if !e.path.is_empty() => Some(PathBuf::from(&e.path)),
            Kind::Files => e.text.lines().next().map(PathBuf::from),
            _ => None,
        }
    }

    fn commands(&self) -> Vec<socle::ui::Command> {
        use socle::ui::Command;
        let e = self.selected();
        let text = e.is_some_and(|e| e.kind == Kind::Text);
        let mut v = vec![
            Command::new("copier", tr!("Copier l'entrée")).group(tr!("Entrée")).keys("Entrée").icon(Icon::Copy).enabled(e.is_some()),
            Command::new("epingler", tr!("Épingler / désépingler")).group(tr!("Entrée")).keys("Ctrl+P").icon(Icon::Pin).enabled(e.is_some()),
            Command::new("supprimer", tr!("Supprimer l'entrée")).group(tr!("Entrée")).keys("Suppr").icon(Icon::Trash).enabled(e.is_some()),
            Command::new("reveler", tr!("Révéler le secret")).group(tr!("Entrée")).keys("Ctrl+R").icon(Icon::Eye).enabled(e.is_some_and(|e| e.secret)),
            Command::new("ocr", tr!("Copier le texte de l'image")).group(tr!("Entrée")).keys("Ctrl+Maj+C").icon(Icon::TextFile).enabled(e.is_some_and(|e| e.kind == Kind::Image && !e.text.trim().is_empty())),
            Command::new("explorer", tr!("Afficher dans l'explorateur")).group(tr!("Entrée")).keys("Ctrl+E").icon(Icon::Folder).enabled(e.is_some_and(|e| Self::file_of(e).is_some())),
            Command::new("agrandir", tr!("Ouvrir l'entrée en grand")).group(tr!("Entrée")).keys(tr!("Espace")).icon(Icon::Fullscreen).enabled(e.is_some()),
            Command::new("annoter", tr!("Annoter l'image")).group(tr!("Entrée")).icon(Icon::Edit).enabled(e.is_some_and(|e| e.kind == Kind::Image)),
            Command::new("jour_avant", tr!("Jour précédent")).group(tr!("Jours")).keys("Alt+←").icon(Icon::ChevronLeft),
            Command::new("jour_apres", tr!("Jour suivant")).group(tr!("Jours")).keys("Alt+→").icon(Icon::ChevronRight),
            Command::new("aujourdhui", tr!("Revenir à aujourd'hui")).group(tr!("Jours")).icon(Icon::Clock),
            Command::new("premier_plan", if self.on_top { tr!("Ne plus garder au premier plan") } else { tr!("Garder la fenêtre au premier plan") }).group(tr!("Fenêtre")).keys("Ctrl+T").icon(Icon::Pin),
            Command::new("fermer_copie", if self.s.fermer_apres_copie { tr!("Garder la fenêtre ouverte après une copie") } else { tr!("Fermer la fenêtre après une copie") }).group("Clip").icon(Icon::Settings),
            Command::new("fermer_focus", if self.s.fermer_perte_focus { tr!("Ne plus fermer en perdant le focus") } else { tr!("Fermer en perdant le focus") }).group("Clip").icon(Icon::Settings),
            Command::new("reglages_fenetre", tr!("Réglages")).group("Clip").icon(Icon::Settings),
            Command::new("capture", tr!("Nouvelle capture")).group(tr!("Capture")).keys(self.s.raccourci_capture.clone()).icon(Icon::Camera),
            Command::new("pause", if self.paused { tr!("Reprendre l'enregistrement") } else { tr!("Mettre l'enregistrement en pause") }).group("Clip").icon(Icon::Pause),
            Command::new("theme", tr!("Basculer clair / sombre")).group("Clip").icon(if self.pal.dark { Icon::Sun } else { Icon::Moon }),
            Command::new("reglages", tr!("Ouvrir le fichier de réglages")).group("Clip").icon(Icon::Settings),
            Command::new("demarrage", if self.s.demarrage_windows { tr!("Ne plus démarrer avec Windows") } else { tr!("Démarrer avec Windows") }).group("Clip").icon(Icon::Power),
            Command::new("quitter", tr!("Quitter Clip")).group("Clip").icon(Icon::Close),
        ];
        for t in transform::Transform::ALL {
            v.push(Command::new(format!("tf:{t:?}"), tr!("Copier en : {t}", t = t.label())).group(tr!("Coller transformé")).icon(Icon::Convert).enabled(text));
        }
        v.extend(socle::i18n::commands());
        v.extend(self.hab.commandes());
        v
    }

    fn run_command(&mut self, id: &str) {
        let sel = self.selected().map(|e| e.id);
        let ctx = self.ctx.clone();
        match self.hab.executer(&ctx, id) {
            Some(socle::theme::Retour::OuvrirApparence) => {
                self.apparence = true;
                return;
            }
            Some(socle::theme::Retour::Fait) => return,
            None => {}
        }
        match id {
            "agrandir" => self.detail = sel.is_some() && !self.detail,
            "annoter" => {
                if let Some(i) = sel {
                    self.annoter(i)
                }
            }
            "jour_avant" => self.changer_jour(true),
            "jour_apres" => self.changer_jour(false),
            "aujourdhui" => self.jour_vu = None,
            "copier" => {
                let ids = self.targets();
                if !ids.is_empty() {
                    self.copy_many(&ids)
                }
            }
            "ocr" => {
                if let Some(e) = self.selected().filter(|e| e.kind == Kind::Image && !e.text.trim().is_empty()) {
                    let t = e.text.clone();
                    match clip::write(self.hwnd as _, &Data::Text(t), false) {
                        Ok(()) => self.copied(),
                        Err(m) => self.toast(m, true),
                    }
                }
            }
            "explorer" => {
                if let Some(p) = self.selected().and_then(Self::file_of) {
                    use std::os::windows::process::CommandExt;
                    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", p.display())).spawn();
                }
            }
            "premier_plan" => {
                self.on_top = !self.on_top;
                self.out.topmost = Some(self.on_top);
                self.toast(if self.on_top { tr!("Au premier plan") } else { tr!("Premier plan désactivé") }, false);
            }
            "fermer_focus" => {
                self.s.fermer_perte_focus = !self.s.fermer_perte_focus;
                self.saver.touch();
                self.toast(if self.s.fermer_perte_focus { tr!("Se ferme en perdant le focus") } else { tr!("Reste ouverte en perdant le focus") }, false);
            }
            "reglages_fenetre" => self.apparence = true,
            "fermer_copie" => {
                self.s.fermer_apres_copie = !self.s.fermer_apres_copie;
                self.saver.touch();
                self.toast(if self.s.fermer_apres_copie { tr!("La fenêtre se fermera après une copie") } else { tr!("La fenêtre reste ouverte après une copie") }, false);
            }
            "epingler" => {
                if let (Some(i), Some(st)) = (sel, self.store.as_mut()) {
                    st.update(i, false, |e| e.pinned = !e.pinned);
                }
            }
            "supprimer" => {
                let ids = self.targets();
                if let Some(st) = self.store.as_mut() {
                    for i in ids {
                        st.delete(i);
                    }
                }
                self.multi.clear();
            }
            "reveler" => {
                if let Some(i) = sel {
                    if !self.revealed.remove(&i) {
                        self.revealed.insert(i);
                    }
                }
            }
            "capture" => self.out.capture = true,
            "pause" => {
                self.paused = !self.paused;
                self.toast(if self.paused { tr!("Enregistrement en pause") } else { tr!("Enregistrement repris") }, false);
            }
            "theme" => {
                // raccourci : l'inverse du thème affiché (enregistré via `hab.modifie()`)
                let m = if self.hab.sombre() { ModeTheme::Clair } else { ModeTheme::Sombre };
                self.hab.set_mode_theme(&ctx, m);
                self.couleurs(&ctx);
            }
            "reglages" => {
                let _ = socle::settings::save(nom_reglages(), &self.s);
                let p = socle::settings::path(nom_reglages());
                let _ = std::process::Command::new("explorer.exe").arg(p).spawn();
            }
            "demarrage" => {
                self.s.demarrage_windows = !self.s.demarrage_windows;
                crate::autostart(self.s.demarrage_windows);
                self.saver.touch();
            }
            "quitter" => self.out.quit = true,
            t if t.starts_with("tf:") => {
                let tf = transform::Transform::ALL.into_iter().find(|x| format!("tf:{x:?}") == t);
                if let (Some(i), Some(tf)) = (sel, tf) {
                    self.copy_entry(i, Some(tf));
                }
            }
            other => {
                if let Some(code) = socle::i18n::run_command(other) {
                    self.s.langue = code.into();
                    self.saver.touch();
                    crate::watch::post(crate::watch::WM_LANG, 0);
                }
            }
        }
    }

    // ---------- dessin ----------

    pub fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        self.hab.debut(ctx);
        self.couleurs(ctx);
        if !self.scene && socle::testmode::enabled() {
            // captures de test : « detail », « apparence », « palette », « q=<recherche> », « d=<recherche> » (aperçu), « jour-1 »
            self.scene = true;
            match std::env::var("MEMOIRE_SCENE").unwrap_or_default().as_str() {
                "detail" => self.detail = true,
                "apparence" => self.apparence = true,
                "palette" => self.palette.open_with("pin"),
                "jour-1" => {
                    self.refresh();
                    self.changer_jour(true)
                }
                q if q.starts_with("d=") => {
                    self.query = q[2..].to_string();
                    self.detail = true;
                }
                q if q.starts_with("q=") => self.query = q[2..].to_string(),
                _ => {}
            }
        }
        if self.hab.modifie() {
            self.s.apparence = self.hab.apparence.clone();
            self.saver.touch();
        }
        if let Some(d) = self.saver.tick(nom_reglages(), &self.s) {
            ctx.request_repaint_after(d);
        }
        if let Some(e) = self.saver.take_error() {
            self.toast(e, true);
        }
        if self.editor.is_some() {
            self.draw_editor(ui);
        } else {
            self.draw_history(ui);
        }
    }

    fn draw_editor(&mut self, root: &mut egui::Ui) {
        let ctx = &root.ctx().clone();
        let pal = self.pal.clone();
        let (mut copy, mut save, mut close, mut undo) = ctx.input_mut(|i| {
            // egui-winit transforme Ctrl+C en Event::Copy : la touche C n'arrive jamais
            (i.consume_key(Modifiers::NONE, Key::Enter) || i.events.contains(&egui::Event::Copy), i.consume_key(Modifiers::COMMAND, Key::S), i.consume_key(Modifiers::NONE, Key::Escape), i.consume_key(Modifiers::COMMAND, Key::Z))
        });
        let Some(ed) = self.editor.as_mut() else { return };
        ctx.input(|i| {
            if i.key_pressed(Key::A) {
                ed.tool = Tool::Arrow
            }
            if i.key_pressed(Key::R) {
                ed.tool = Tool::Rect
            }
            if i.key_pressed(Key::B) {
                ed.tool = Tool::Blur
            }
        });
        let mut changed = false;
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(pal.bg).inner_margin(8)).show(root, |ui| {
            ui.horizontal(|ui| {
                for (t, ic, tip) in [(Tool::Arrow, Icon::ArrowRight, tr!("Flèche (A)")), (Tool::Rect, Icon::Crop, tr!("Cadre (R)")), (Tool::Blur, Icon::Filter, tr!("Flou (B)"))] {
                    let look = if ed.tool == t { Look::active(&pal) } else { Look::tool(&pal) };
                    if icons::button(ui, ic, 32.0, look, tip).clicked() {
                        ed.tool = t;
                    }
                }
                ui.add_space(8.0);
                undo |= icons::button(ui, Icon::Undo, 32.0, Look::tool(&pal), tr!("Annuler (Ctrl+Z)")).clicked();
                ui.add_space(8.0);
                copy |= icons::button(ui, Icon::Copy, 32.0, Look::tool(&pal), tr!("Copier (Entrée)")).clicked();
                save |= icons::button(ui, Icon::Save, 32.0, Look::tool(&pal), tr!("Enregistrer en PNG et copier (Ctrl+S)")).clicked();
                close |= icons::button(ui, Icon::Close, 32.0, Look::tool(&pal), tr!("Fermer sans garder (Échap)")).clicked();
                ui.label(egui::RichText::new(format!("{} × {}", ed.w, ed.h)).size(taille::META).color(pal.muted));
            });
            ui.add_space(6.0);
            let avail = ui.available_size();
            let (iw, ih) = (ed.w as f32, ed.h as f32);
            let k = (avail.x / iw).min(avail.y / ih).min(1.0 / ui.ctx().pixels_per_point());
            let (rect, r) = ui.allocate_exact_size(vec2(iw * k, ih * k), Sense::drag());
            ui.painter().image(ed.tex.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            let to_img = |p: egui::Pos2| (((p.x - rect.left()) / k).clamp(0.0, iw), ((p.y - rect.top()) / k).clamp(0.0, ih));
            if r.drag_started() {
                ed.drag = r.interact_pointer_pos().map(to_img);
            }
            if let (Some(a), Some(p)) = (ed.drag, ui.ctx().pointer_latest_pos()) {
                let b = to_img(p);
                let sp = |q: (f32, f32)| pos2(rect.left() + q.0 * k, rect.top() + q.1 * k);
                let st = Stroke::new(3.0, Color32::from_rgb(229, 59, 59));
                match ed.tool {
                    Tool::Arrow => {
                        ui.painter().arrow(sp(a), sp(b) - sp(a), st);
                    }
                    Tool::Rect => {
                        ui.painter().rect_stroke(Rect::from_two_pos(sp(a), sp(b)), 0, st, egui::StrokeKind::Middle);
                    }
                    Tool::Blur => {
                        ui.painter().rect_filled(Rect::from_two_pos(sp(a), sp(b)), 0, Color32::from_gray(128).gamma_multiply(0.6));
                    }
                }
                if r.drag_stopped() {
                    if (a.0 - b.0).abs() + (a.1 - b.1).abs() > 3.0 {
                        ed.marks.push(Mark { tool: ed.tool, a, b });
                        changed = true;
                    }
                    ed.drag = None;
                }
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        });
        if undo && ed.marks.pop().is_some() {
            changed = true;
        }
        if changed {
            let img = annotate::render(&ed.base, ed.w, ed.h, &ed.marks);
            ed.tex.set(egui::ColorImage::from_rgba_unmultiplied([ed.w as usize, ed.h as usize], &img), egui::TextureOptions::LINEAR);
        }
        if close {
            self.editor = None;
            self.out.hide = true;
        } else if copy || save {
            self.finish_capture(save);
        }
    }

    /// Copie l'image annotée, la garde dans l'historique (OCR en fond) et l'enregistre si demandé.
    fn finish_capture(&mut self, save: bool) {
        let Some(ed) = self.editor.take() else { return };
        let img = annotate::render(&ed.base, ed.w, ed.h, &ed.marks);
        let data = Data::Image { rgba: img, w: ed.w, h: ed.h };
        if let Err(m) = clip::write(self.hwnd as _, &data, false) {
            self.toast(m, true);
        }
        let Data::Image { rgba, w, h } = data else { return };
        let mut saved = String::new();
        if save {
            let dir = self.s.dossier_captures.clone().map(PathBuf::from).unwrap_or_else(captures_dir);
            let name = format!("{} {}.png", tr!("Capture"), chrono::Local::now().format("%Y-%m-%d %H.%M.%S"));
            let p = dir.join(name);
            saved = p.to_string_lossy().into_owned();
            let (rgba2, wake) = (rgba.clone(), self.wake.clone());
            std::thread::spawn(move || {
                let _ = std::fs::create_dir_all(&dir);
                match image::save_buffer(&p, &rgba2, w, h, image::ColorType::Rgba8) {
                    Ok(()) => wake(Job::Info(tr!("Enregistrée : {p}", p = p.display()), false)),
                    Err(e) => wake(Job::Info(tr!("Enregistrement impossible : {e}", e = e), true)),
                }
            });
        }
        if let Some(st) = self.store.as_mut() {
            let t = now();
            let e = Entry { kind: Kind::Image, t, created: t, src: "Capture".into(), w, h, path: saved, hash: store::hash(&rgba) ^ 1, ..Default::default() };
            let (id, new) = st.add(e);
            if new {
                store::count(&self.dir, true);
                let _ = self.ocr_tx.send((id, Some((rgba, w, h))));
            }
        }
        self.out.hide = true;
    }
}

/// Sombre de Mémoire : brun nuit chaud (maquette « Fil ») au lieu du bleu nuit du socle.
fn chaud(mut p: Palette) -> Palette {
    use theme::hex;
    p.bg = hex(0x14110D);
    p.chrome = hex(0x110E0B);
    p.surface = hex(0x1E1914);
    p.side = hex(0x1A1611);
    p.code = hex(0x120F0C);
    p.border = hex(0x3A3026);
    p.soft = hex(0x2A231B);
    p.text = hex(0xF3E7D3);
    p.muted = hex(0xA89A86);
    p.hover_bg = hex(0x2A231B);
    p.live_bg = hex(0x2A2117);
    p
}

/// Début d'un texte sur une ligne (une ligne de liste n'en montre jamais plus).
pub fn one_line(t: &str) -> String {
    t.split_whitespace().take(60).collect::<Vec<_>>().join(" ").chars().take(300).collect()
}

fn human(b: u64) -> String {
    match b {
        0 => String::new(),
        b if b < 1024 => tr!("{v} o", v = b),
        b if b < 1 << 20 => tr!("{v} Ko", v = format!("{:.0}", b as f64 / 1024.0)),
        b => tr!("{v} Mo", v = format!("{:.1}", b as f64 / 1048576.0)),
    }
}

fn captures_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    home.join("Pictures").join("Captures")
}

/// Thread de fond en priorité basse : enregistre les images (PNG chiffré) puis lit leur texte (OCR).
/// `None` en image = relire depuis le disque (OCR resté à faire).
fn spawn_worker(dir: &std::path::Path, wake: Wake, ocr: bool) -> std::sync::mpsc::Sender<(u64, Option<(Vec<u8>, u32, u32)>)> {
    let (tx, rx) = std::sync::mpsc::channel::<(u64, Option<(Vec<u8>, u32, u32)>)>();
    let dir = dir.to_path_buf();
    std::thread::Builder::new()
        .name("ocr".into())
        .spawn(move || {
            crate::low_thread_priority();
            let Ok(rd) = store::ImageReader::new(&dir) else { return };
            while let Ok((id, img)) = rx.recv() {
                let img = match img {
                    Some((rgba, w, h)) => {
                        match rd.save(id, &rgba, w, h) {
                            Ok(size) => {
                                let _ = rd.thumb_from(id, &rgba, w, h);
                                wake(Job::Saved(id, size))
                            }
                            Err(e) => wake(Job::Info(tr!("Image non gardée : {e}", e = e), true)),
                        }
                        Some((rgba, w, h))
                    }
                    None => rd.load(id).ok(),
                };
                if let (true, Some((rgba, w, h))) = (ocr, img) {
                    let text = std::panic::catch_unwind(|| crate::ocr::recognize(&rgba, w, h)).ok().and_then(|r| r.ok()).unwrap_or_default();
                    wake(Job::Ocr(id, text));
                }
            }
        })
        .ok();
    tx
}

/// Miniatures (360 px, chiffrées sur le disque) : chargées à la demande pour les lignes visibles.
fn spawn_thumbs(dir: &std::path::Path, wake: Wake) -> std::sync::mpsc::Sender<u64> {
    let (tx, rx) = std::sync::mpsc::channel::<u64>();
    let dir = dir.to_path_buf();
    std::thread::Builder::new()
        .name("miniatures".into())
        .spawn(move || {
            let Ok(rd) = store::ImageReader::new(&dir) else { return };
            while let Ok(id) = rx.recv() {
                if let Ok((rgba, w, h)) = rd.thumb(id) {
                    wake(Job::Thumb(id, rgba, w, h));
                }
            }
        })
        .ok();
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bug de la v0.1.0 : les lignes de l'historique se plaçaient côte à côte (mise en page horizontale
    /// héritée) : on ne voyait qu'une entrée, chaque copie semblait remplacer la précédente.
    #[test]
    fn historique_en_colonne() {
        let dir = store::tests::tmp("ui");
        let ctx = egui::Context::default();
        let wake: Wake = Arc::new(|_| {});
        let mut a = App::new(&ctx, Settings { ocr: false, ..Default::default() }, dir, wake);
        for s in ["un", "deux", "trois"] {
            a.store.as_mut().unwrap().add(Entry { text: s.into(), hash: store::hash(s.as_bytes()), t: now(), ..Default::default() });
        }
        for _ in 0..3 {
            let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(980.0, 620.0))), ..Default::default() };
            ctx.run_ui(raw, |ui| a.frame(ui)).textures_delta.clear(); // pas de rendu ici
        }
        // v0.4.0 : cartes en colonnes ; l'esprit du test reste : toutes visibles, aucune cachée sous une autre
        assert_eq!(a.rows.len(), 3, "trois cartes visibles");
        for (i, r) in a.rows.iter().enumerate() {
            assert!(a.rows[i + 1..].iter().all(|o| !o.shrink(0.5).intersects(*r)), "cartes superposées : {:?}", a.rows);
        }
        assert!(a.rows.iter().all(|r| r.right() <= 980.0 && r.bottom() <= 620.0), "cartes dans la fenêtre");
        assert_eq!(a.sections.len(), 1, "vue du jour : une seule section");
    }
}

#[cfg(test)]
mod tests_v2 {
    use super::*;

    fn app(name: &str) -> (egui::Context, App) {
        let ctx = egui::Context::default();
        let a = App::new(&ctx, Settings { ocr: false, ..Default::default() }, store::tests::tmp(name), Arc::new(|_| {}));
        (ctx, a)
    }

    /// Démarrage caché avec Windows : une capture arrivait avant toute image dessinée, et était perdue.
    #[test]
    fn capture_avant_la_premiere_image() {
        let (_ctx, mut a) = app("shot");
        a.on_job(Job::Shot(None));
        assert!(!a.out.hide, "une capture annulée ne doit pas refermer la prochaine ouverture");
        a.on_job(Job::Shot(Some(Shot { rgba: vec![255; 16], w: 2, h: 2 })));
        assert!(a.editing());
    }

    #[test]
    fn la_selection_suit_son_entree() {
        let (_ctx, mut a) = app("sel");
        let add = |a: &mut App, s: &str| a.store.as_mut().unwrap().add(Entry { text: s.into(), hash: store::hash(s.as_bytes()), t: now(), ..Default::default() }).0;
        let un = add(&mut a, "un");
        add(&mut a, "deux");
        a.refresh();
        a.sel = 1;
        add(&mut a, "trois");
        a.refresh();
        assert_eq!(a.selected().unwrap().id, un);
    }

    /// Vue du jour : seulement les entrées du jour, ← pour la veille, recherche dans tout
    /// l'historique regroupée par jour, « Épinglés » sur tous les jours.
    #[test]
    fn jours_et_recherche() {
        let (_ctx, mut a) = app("jours");
        let auj = chrono::Local::now().date_naive();
        let hier_t = cartes::debut(auj) - 3600;
        let st = a.store.as_mut().unwrap();
        let (vieux, _) = st.add(Entry { text: "facture hier".into(), hash: 1, t: hier_t, pinned: true, ..Default::default() });
        let (neuf, _) = st.add(Entry { text: "facture aujourd'hui".into(), hash: 2, t: now(), ..Default::default() });
        a.refresh();
        assert_eq!(a.results, vec![neuf], "aujourd'hui seulement");
        assert_eq!(a.comptes[0], 1);
        assert_eq!(a.comptes[5], 1, "épingles comptées sur tout l'historique");
        a.changer_jour(true);
        a.refresh();
        assert_eq!(a.results, vec![vieux], "la veille");
        a.changer_jour(false);
        a.refresh();
        assert_eq!(a.jour_vu, None, "retour à aujourd'hui");
        a.query = "facture".into();
        a.refresh();
        assert_eq!(a.results, vec![neuf, vieux], "récent d'abord");
        assert_eq!(a.sections.len(), 2, "un groupe par jour");
        a.query.clear();
        a.filter = 5;
        a.refresh();
        assert_eq!(a.results, vec![vieux], "épingles de tous les jours");
    }

    #[test]
    fn liens_reconnus() {
        assert!(is_link("https://exemple.fr/a?b=1"));
        assert!(is_link("  www.exemple.fr "));
        assert!(!is_link("voir https://exemple.fr"));
        assert!(!is_link("bonjour"));
    }

    #[test]
    fn dropfiles_format() {
        let b = crate::drag::dropfiles(&[PathBuf::from(r"C:\a.png"), PathBuf::from(r"C:\b c.png")]);
        assert_eq!(&b[..4], &20i32.to_le_bytes());
        assert_eq!(&b[16..20], &1i32.to_le_bytes(), "chemins en UTF-16");
        assert_eq!(b.len(), 20 + (8 + 1 + 10 + 1 + 1) * 2);
        assert!(b.ends_with(&[0, 0, 0, 0]));
    }

    /// Multi-sélection : textes fusionnés dans l'ordre du clic, images exportées en PNG puis effacées au redémarrage.
    #[test]
    fn selection_multiple() {
        let dir = store::tests::tmp("multi");
        let wake: Wake = Arc::new(|_| {});
        let ctx = egui::Context::default();
        let mut a = App::new(&ctx, Settings { ocr: false, ..Default::default() }, dir.clone(), wake.clone());
        let st = a.store.as_mut().unwrap();
        let (x, _) = st.add(Entry { text: "un".into(), hash: 1, t: now(), ..Default::default() });
        let (y, _) = st.add(Entry { text: "deux".into(), hash: 2, t: now(), ..Default::default() });
        let (text, files) = a.gather(&[y, x]).unwrap();
        assert_eq!(text.as_deref(), Some("deux\nun"));
        assert!(files.is_empty());
        // image : PNG lisible écrit sous glisser\
        let rd = store::ImageReader::new(&dir).unwrap();
        let st = a.store.as_mut().unwrap();
        let (im, _) = st.add(Entry { kind: Kind::Image, w: 2, h: 2, hash: 3, t: now(), ..Default::default() });
        rd.save(im, &[255u8; 16], 2, 2).unwrap();
        let (_, files) = a.gather(&[im]).unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].starts_with(dir.join("glisser")) && image::open(&files[0]).is_ok());
        drop(a);
        let _a = App::new(&ctx, Settings { ocr: false, ..Default::default() }, dir.clone(), wake);
        assert!(!dir.join("glisser").exists(), "fichiers temporaires nettoyés");
    }
}

/// Journal de démonstration pour les captures et les mesures (jamais celui de l'utilisateur) :
/// `MEMOIRE_DEMO_DIR=<dossier> cargo test --release journal_de_demo -- --ignored`.
/// Images dessinées par le test ; textes fictifs (en anglais).
#[cfg(test)]
mod demo {
    use super::*;

    #[test]
    #[ignore]
    fn journal_de_demo() {
        let Some(dir) = std::env::var_os("MEMOIRE_DEMO_DIR").map(PathBuf::from) else { return };
        assert!(!dir.starts_with(socle::paths::cache_dir("Memoire")) && !dir.starts_with(socle::paths::cache_dir("Clip")), "jamais le vrai journal");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = Store::open(&dir).unwrap();
        let rd = store::ImageReader::new(&dir).unwrap();
        // images inventées : dégradé et formes, écrites dans le dossier de démonstration
        let mur = |_: &str, f: &str| {
            let (c1, c2) = match f { "a" => ([40u8, 90, 160], [230u8, 180, 90]), "b" => ([30, 120, 90], [200, 230, 200]), _ => ([120, 60, 140], [240, 150, 130]) };
            let im = image::RgbImage::from_fn(960, 600, |x, y| {
                let k = (x + y) as f32 / 1560.0;
                let m = |i: usize| (c1[i] as f32 * (1.0 - k) + c2[i] as f32 * k) as u8;
                let (dx, dy) = (x as i32 - 480, y as i32 - 300);
                if dx * dx + dy * dy < 130 * 130 || (x > 60 && x < 300 && y > 400 && y < 540) { image::Rgb([245, 245, 240]) } else { image::Rgb([m(0), m(1), m(2)]) }
            });
            let p = dir.join(format!("demo-{f}.png"));
            im.save(&p).unwrap();
            p
        };
        let t0 = now();
        let auj = cartes::debut(chrono::Local::now().date_naive());
        // (minutes avant maintenant, texte, épinglé, secret, image, source)
        let mut n = 0u64;
        let mut ajoute = |st: &mut Store, min: i64, texte: &str, epingle: bool, secret: bool, image: Option<(PathBuf, &str)>, src: &str| {
            n += 1;
            // aujourd'hui : jamais avant minuit (sinon l'entrée glisserait à hier)
            let t = if min < 24 * 60 { (t0 - min * 60).max(auj + 60 + n as i64) } else { t0 - min * 60 };
            let mut e = Entry { t, created: t, src: src.into(), pinned: epingle, secret, hash: 1000 + n, ..Default::default() };
            match image {
                Some((p, ocr)) => {
                    let img = socle::images::thumbnail(&p, 1600, &socle::Cancel::new()).unwrap();
                    let (w, h) = img.dimensions();
                    e.kind = Kind::Image;
                    e.w = w;
                    e.h = h;
                    e.text = ocr.into();
                    e.ocr_done = true;
                    let (id, _) = st.add(e);
                    let raw = img.into_raw();
                    let size = rd.save(id, &raw, w, h).unwrap();
                    rd.thumb_from(id, &raw, w, h).unwrap();
                    st.update(id, false, |e| e.size = size);
                }
                None if texte.starts_with("C:\\") => {
                    e.kind = Kind::Files;
                    e.text = texte.into();
                    e.size = texte.len() as u64;
                    st.add(e);
                }
                None => {
                    e.text = texte.into();
                    e.size = texte.len() as u64;
                    st.add(e);
                }
            }
        };
        // du plus ancien au plus récent (l'historique met le dernier ajout en tête)
        for (j, l) in [(6, "Groceries: bread, coffee, tomatoes"), (5, "https://www.rust-lang.org/learn"), (4, "cargo build --release")] {
            ajoute(&mut st, j * 1440 + 300, l, false, false, None, "notes.exe");
        }
        for (k, l) in ["https://github.com/emilk/egui/releases", "npm run build", "Dentist appointment Tuesday 4:30 PM", "{\"city\": \"Austin\", \"zip\": 73301}", "C:\\Projects\\demo\\budget-2027.xlsx"].iter().enumerate() {
            ajoute(&mut st, 2 * 1440 + 200 - k as i64 * 30, l, false, false, None, "browser.exe");
        }
        ajoute(&mut st, 1440 + 400, "", false, false, Some((mur("", "b"), "")), "Capture");
        for (k, l) in ["Thanks for the feedback, I'll look at it tomorrow morning.", "https://doc.rust-lang.org/std/collections/struct.HashMap.html", "git checkout -b theme-colors", "C:\\Projects\\demo\\meeting-notes.docx", "Case number: 2027-0412-B"].iter().enumerate() {
            ajoute(&mut st, 1440 + 300 - k as i64 * 40, l, false, false, None, "editor.exe");
        }
        ajoute(&mut st, 200, "12 Elm Street, Springfield (fictional address)", false, false, None, "mail.exe");
        ajoute(&mut st, 130, "cargo test --release --features full", false, false, None, "terminal.exe");
        ajoute(&mut st, 120, "https://files.community", false, false, None, "browser.exe");
        ajoute(&mut st, 70, "", false, false, Some((mur("", "c"), "")), "browser.exe");
        ajoute(&mut st, 60, "C:\\Projects\\demo\\Q3 report.docx\nC:\\Projects\\demo\\appendix.pdf", false, false, None, "files.exe");
        ajoute(&mut st, 31, "{\"id\": 42, \"status\": \"ok\", \"retries\": 3}", false, false, None, "editor.exe");
        ajoute(&mut st, 20, "ghp_Example0Fake1Token2ForDemo3Only", false, true, None, "terminal.exe");
        ajoute(&mut st, 15, "Team meeting Thursday at 2 PM: bring the mockups, the list of choices and the startup measurements.", true, false, None, "chat.exe");
        ajoute(&mut st, 12, "", false, false, Some((mur("", "a"), "Team meeting agenda: mockups, background choice, startup measurements")), "Capture");
        ajoute(&mut st, 5, "git push origin theme-colors", false, false, None, "terminal.exe");
        ajoute(&mut st, 2, "https://doc.rust-lang.org/book/ch16-00-concurrency.html", false, false, None, "browser.exe");
        assert!(st.entries.len() > 20);
    }
}
