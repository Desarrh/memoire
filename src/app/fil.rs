//! Dessin de l'historique, maquette « Fil » : grand titre, recherche, filtres en pastilles, jour
//! affiché et jours récents, cartes par genre en colonnes (qui se soulèvent au survol), aperçu
//! en grand (Espace), fenêtre « Apparence ». Sur un fond d'image, en-tête, cartes et pied sont des plaques de verre séparées.

use super::{App, filters, now, src_label};
use crate::cartes::{self, Genre};
use crate::store::{Entry, Kind};
use crate::transform;
use egui::{Align2, Color32, CornerRadius, FontId, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use socle::icons::{self, Icon};
use socle::theme::{self, Palette, anim};
use socle::tr;

const MARGE: f32 = 28.0;
const ECART: f32 = 14.0;
const RAYON: f32 = 8.0;
/// Largeur minimale d'une colonne de cartes.
const COLONNE: f32 = 250.0;

fn f(t: f32) -> FontId {
    FontId::proportional(t)
}
fn fb(t: f32) -> FontId {
    FontId::new(t, theme::bold())
}
fn cr(r: f32) -> CornerRadius {
    CornerRadius::same(r.round().clamp(0.0, 255.0) as u8)
}

fn texte(ui: &Ui, pos: Pos2, al: Align2, s: &str, font: FontId, c: Color32) -> Rect {
    ui.painter().text(pos, al, s, font, c)
}

/// Icône d'un fichier selon son extension.
fn icone_fichier(nom: &str) -> Icon {
    let ext = nom.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => Icon::Pdf,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "heic" | "avif" => Icon::Image,
        "mp4" | "mkv" | "mov" | "avi" | "webm" => Icon::Video,
        "mp3" | "flac" | "wav" | "ogg" | "m4a" => Icon::Audio,
        "zip" | "7z" | "rar" | "tar" | "gz" => Icon::Archive,
        "rs" | "py" | "js" | "ts" | "json" | "toml" | "c" | "cpp" | "h" | "cs" | "go" | "html" | "css" => Icon::Code,
        _ if !nom.contains('.') => Icon::Folder,
        _ => Icon::File,
    }
}

fn icone_genre(g: Genre) -> Icon {
    match g {
        Genre::Lien => Icon::Link,
        Genre::Commande => Icon::Terminal,
        Genre::Image => Icon::Image,
        Genre::Secret => Icon::Eye,
        Genre::Json => Icon::Code,
        Genre::Fichier => Icon::File,
        Genre::Texte => Icon::TextFile,
    }
}

/// Nom du genre d'une entrée (une capture s'appelle « Capture »).
fn nom_carte(g: Genre, e: &Entry) -> &'static str {
    if g == Genre::Image && e.src == "Capture" { tr!("Capture") } else { g.nom() }
}

/// Bouton (icône + texte), aplat net : accent pour l'action principale, liseré sinon.
fn bouton(ui: &mut Ui, p: &Palette, ic: Icon, label: &str, principal: bool, actif: bool) -> egui::Response {
    let (fg, font) = if principal { (p.on_accent, fb(13.5)) } else { (p.text, f(13.5)) };
    let g = ui.painter().layout_no_wrap(label.into(), font, fg);
    let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 44.0, 34.0), Sense::click());
    let fill = if principal {
        p.accent
    } else if actif {
        p.sel_bg
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(r, cr(6.0), fill, Stroke::new(1.0, if principal { p.accent } else { p.border }), StrokeKind::Inside);
    let voile = if p.dark { Color32::WHITE.gamma_multiply(0.08) } else { Color32::BLACK.gamma_multiply(0.06) };
    anim::fond(ui, r, &resp, false, voile, voile, cr(6.0));
    icons::paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 19.0, r.center().y), vec2(15.0, 15.0)), ic, fg);
    ui.painter().galley(pos2(r.left() + 33.0, r.center().y - g.size().y / 2.0), g, fg);
    resp
}

impl App {
    /// Fond d'une carte : aplat net et liseré fin (sur un fond d'image, l'aplat est la surface
    /// translucide posée sur le verre de la carte).
    fn fond_carte(&self, sel: bool, hov: f32) -> (Color32, Stroke) {
        let p = &self.pal;
        let base = if p.dark || self.hab.avec_image() { p.surface } else { theme::blend(p.surface, Color32::WHITE, 0.45) };
        let bord = if sel { Stroke::new(1.5, p.accent) } else { Stroke::new(1.0, theme::blend(p.border, p.muted, 0.5 * hov)) };
        (base, bord)
    }

    pub(super) fn draw_history(&mut self, root: &mut Ui) {
        let ctx = &root.ctx().clone();
        self.refresh();
        let cmds = self.commands();
        let op = self.opaque;
        if self.palette.handle_shortcut(ctx) {
            self.focus_search = false;
        }
        if let Some(id) = self.palette.show(ctx, &op, &cmds) {
            self.run_command(&id);
            self.focus_search = true;
        }
        socle::ui::help_window(ctx, &op, &mut self.help, &cmds);
        let modal = self.palette.is_open() || self.help || self.apparence;
        if !modal {
            self.keys(ctx);
            // la touche a pu changer de jour ou de filtre : résultats à jour avant le dessin
            self.refresh();
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE).show(root, |ui| {
            let mut s = ui.max_rect();
            let image = self.hab.avec_image();
            // plaques de l'en-tête et du pied, dessinées sous leur contenu (taille connue après)
            let plaques = [ui.painter().add(egui::Shape::Noop), ui.painter().add(egui::Shape::Noop)];
            if image {
                s = s.shrink(12.0);
            }
            let y = self.entete(ui, s, modal);
            let y = self.barre_jour(ui, s, y);
            let bas = s.bottom() - 34.0;
            let mut zone = Rect::from_min_max(pos2(s.left() + MARGE, y + 10.0), pos2(s.right() - MARGE, bas - 6.0));
            if image {
                // sur une image : en-tête, cartes et pied flottent séparément, l'image se voit entre eux
                let reflet = if self.pal.dark { Color32::WHITE.gamma_multiply(0.14) } else { Color32::WHITE.gamma_multiply(0.6) };
                for (k, r) in [Rect::from_min_max(s.min, pos2(s.right(), y + 10.0)), Rect::from_min_max(pos2(s.left(), bas), s.max)].into_iter().enumerate() {
                    self.hab.marquer(ui.ctx(), r, 12.0);
                    ui.painter().set(plaques[k], egui::epaint::RectShape::new(r, cr(12.0), self.pal.surface, Stroke::new(1.0, reflet), StrokeKind::Inside));
                }
                zone = Rect::from_min_max(pos2(zone.left(), y + 22.0), pos2(zone.right(), bas - 12.0));
            }
            ui.scope_builder(egui::UiBuilder::new().max_rect(zone), |ui| self.cartes(ui));
            self.pied(ui, s);
        });
        if self.detail {
            self.draw_detail(ctx);
        }
        if self.apparence {
            self.draw_apparence(ctx);
        }
    }

    /// Titre, compteur, Capture, recherche, filtres. Renvoie le bas de la zone.
    fn entete(&mut self, ui: &mut Ui, s: Rect, modal: bool) -> f32 {
        let p = self.pal;
        let (lx, rx) = (s.left() + MARGE, s.right() - MARGE);
        let ty = s.top() + 40.0;
        let titre = texte(ui, pos2(lx, ty), Align2::LEFT_CENTER, "Mémoire", FontId::new(32.0, theme::display()), p.text);
        let n = self.store.as_ref().map_or(0, |s| s.entries.len());
        texte(ui, pos2(titre.right() + 16.0, ty + 5.0), Align2::LEFT_CENTER, &tr!("{n} entrée · chiffrée sur ce PC|{n} entrées · chiffrées sur ce PC", n = n), f(13.0), p.muted);
        // Capture (bouton principal), Apparence
        let lab = format!("{}  {}", tr!("Capture"), self.s.raccourci_capture);
        let g = ui.painter().layout_no_wrap(lab, fb(13.0), p.on_accent);
        let cap = Rect::from_min_size(pos2(rx - g.size().x - 50.0, ty - 17.0), vec2(g.size().x + 50.0, 34.0));
        let rc = ui.interact(cap, Id::unique("capture"), Sense::click()).on_hover_text(tr!("Nouvelle capture"));
        ui.painter().rect_filled(cap, cr(6.0), p.accent);
        anim::fond(ui, cap, &rc, false, Color32::WHITE.gamma_multiply(0.12), Color32::WHITE.gamma_multiply(0.12), cr(6.0));
        icons::paint(ui.painter(), Rect::from_center_size(pos2(cap.left() + 21.0, cap.center().y), vec2(16.0, 16.0)), Icon::Camera, p.on_accent);
        ui.painter().galley(pos2(cap.left() + 38.0, cap.center().y - g.size().y / 2.0), g, p.on_accent);
        if rc.clicked() {
            self.run_command("capture");
        }
        let ap = Rect::from_center_size(pos2(cap.left() - 26.0, ty), vec2(34.0, 34.0));
        let ra = ui.interact(ap, Id::unique("apparence"), Sense::click()).on_hover_text(tr!("Apparence : fond, flou, accent…"));
        anim::fond(ui, ap, &ra, self.apparence, p.hover_bg, p.sel_bg, cr(6.0));
        icons::paint(ui.painter(), ap.shrink(9.0), Icon::Image, if ra.hovered() { p.accent } else { p.muted });
        if ra.clicked() {
            self.apparence = !self.apparence;
        }

        // recherche (dans tout l'historique)
        let sr = Rect::from_min_size(pos2(lx, s.top() + 72.0), vec2(rx - lx, 44.0));
        let sid = Id::unique("recherche");
        let focus = ui.memory(|m| m.has_focus(sid));
        let (fond, _) = self.fond_carte(false, 0.0);
        ui.painter().rect(sr, cr(RAYON), fond, Stroke::new(1.0, if focus { p.accent } else { p.border }), StrokeKind::Inside);
        icons::paint(ui.painter(), Rect::from_center_size(pos2(sr.left() + 24.0, sr.center().y), vec2(18.0, 18.0)), Icon::Search, p.accent);
        let droite = if self.query.is_empty() {
            let k = format!("{} · Ctrl+K", self.s.raccourci_historique);
            texte(ui, pos2(sr.right() - 16.0, sr.center().y), Align2::RIGHT_CENTER, &k, f(12.0), p.muted).left()
        } else {
            let cl = Rect::from_center_size(pos2(sr.right() - 22.0, sr.center().y), vec2(24.0, 24.0));
            let rcl = ui.interact(cl, sid.with("vider"), Sense::click()).on_hover_text(tr!("Effacer"));
            anim::fond(ui, cl, &rcl, false, p.hover_bg, p.hover_bg, cr(6.0));
            icons::paint(ui.painter(), cl.shrink(6.0), Icon::Close, p.muted);
            if rcl.clicked() {
                self.query.clear();
                self.focus_search = true;
            }
            let n = self.results.len();
            let t = texte(ui, pos2(cl.left() - 8.0, sr.center().y), Align2::RIGHT_CENTER, &tr!("{n} résultat|{n} résultats", n = n), f(12.0), p.muted);
            t.left()
        };
        let er = Rect::from_min_max(pos2(sr.left() + 46.0, sr.top()), pos2(droite - 10.0, sr.bottom()));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(er).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let r = child.add(
            egui::TextEdit::singleline(&mut self.query)
                .id(sid)
                .hint_text(egui::RichText::new(tr!("Chercher dans tout l'historique : texte, liens et texte des images")).color(p.muted))
                .frame(egui::Frame::NONE)
                .desired_width(er.width())
                .margin(egui::Margin::ZERO)
                .font(f(15.0))
                .text_color(p.text)
                .align(egui::Align2::LEFT_CENTER),
        );
        if self.focus_search && !modal {
            r.request_focus();
            self.focus_search = false;
        }

        // filtres en onglets, avec leur nombre dans la portée affichée
        let mut x = lx;
        let fy = sr.bottom() + 12.0;
        for (i, nom) in filters().iter().enumerate() {
            let c = self.comptes[i].to_string();
            let on = self.filter == i;
            let gn = ui.painter().layout_no_wrap(nom.to_string(), if on { fb(13.5) } else { f(13.5) }, p.text);
            let gc = ui.painter().layout_no_wrap(c.clone(), f(12.0), p.muted);
            let r = Rect::from_min_size(pos2(x, fy), vec2(gn.size().x + gc.size().x + 6.0, 30.0));
            let resp = ui.interact(r, Id::unique(("filtre", i)), Sense::click());
            let fg = if on || resp.hovered() { p.text } else { p.muted };
            texte(ui, pos2(r.left(), r.center().y), Align2::LEFT_CENTER, nom, if on { fb(13.5) } else { f(13.5) }, fg);
            texte(ui, pos2(r.right(), r.center().y + 1.0), Align2::RIGHT_CENTER, &c, f(12.0), p.muted);
            if on {
                ui.painter().hline(r.left()..=r.right(), r.bottom() - 1.0, Stroke::new(2.0, p.accent));
            }
            if resp.clicked() {
                self.filter = i;
                self.focus_search = true;
            }
            x = r.right() + 22.0;
        }
        ui.painter().hline(lx..=rx, fy + 30.0, Stroke::new(1.0, p.border));
        fy + 30.0
    }

    /// Jour affiché (← →) et jours récents ; en recherche : « dans tout l'historique ».
    fn barre_jour(&mut self, ui: &mut Ui, s: Rect, y: f32) -> f32 {
        let p = self.pal;
        let (lx, rx) = (s.left() + MARGE, s.right() - MARGE);
        let cy = y + 30.0;
        let auj = chrono::Local::now().date_naive();
        let cherche = !self.query.trim().is_empty();
        if cherche || self.filter == 5 {
            let t = if cherche { tr!("Dans tout l'historique, par jour") } else { tr!("Toutes les épingles, par jour") };
            texte(ui, pos2(lx, cy), Align2::LEFT_CENTER, t, fb(15.0), p.text);
            return cy + 14.0;
        }
        let jour = self.jour_vu.unwrap_or(auj);
        let fleche = |ui: &mut Ui, c: Pos2, ic: Icon, actif: bool, id: &str, aide: &str| -> bool {
            let r = Rect::from_center_size(c, vec2(28.0, 28.0));
            let resp = ui.interact(r, Id::unique(id), if actif { Sense::click() } else { Sense::hover() }).on_hover_text(aide);
            if actif {
                anim::fond(ui, r, &resp, false, p.hover_bg, p.hover_bg, cr(8.0));
            }
            icons::paint(ui.painter(), r.shrink(7.0), ic, if actif { p.text } else { p.muted.gamma_multiply(0.4) });
            actif && resp.clicked()
        };
        let plus_ancien = self.jours.iter().any(|d| d.0 < jour);
        if fleche(ui, pos2(lx + 12.0, cy), Icon::ChevronLeft, plus_ancien, "jour<", tr!("Jour précédent (←)")) {
            self.changer_jour(true);
        }
        let t = texte(ui, pos2(lx + 32.0, cy), Align2::LEFT_CENTER, &cartes::titre_jour(jour, auj), fb(15.0), p.text);
        if fleche(ui, pos2(t.right() + 18.0, cy), Icon::ChevronRight, jour < auj, "jour>", tr!("Jour suivant (→)")) {
            self.changer_jour(false);
        }
        // jours récents cliquables, avec leur nombre d'entrées (de droite à gauche)
        let mut x = rx;
        let min_x = t.right() + 48.0;
        let mut recents: Vec<(chrono::NaiveDate, usize)> = self.jours.iter().take(8).copied().collect();
        if recents.first().is_none_or(|d| d.0 != auj) {
            recents.insert(0, (auj, 0));
        }
        let mut places = Vec::new();
        for (d, n) in &recents {
            let lab = cartes::jour_pastille(*d, auj);
            let w = ui.painter().layout_no_wrap(lab.clone(), f(12.5), p.text).size().x + ui.painter().layout_no_wrap(n.to_string(), f(11.5), p.muted).size().x + 28.0;
            if x - w < min_x {
                break;
            }
            x -= w;
            places.push((Rect::from_min_size(pos2(x, cy - 13.0), vec2(w, 26.0)), *d, *n, lab));
            x -= 6.0;
        }
        for (r, d, n, lab) in places {
            let on = d == jour;
            let resp = ui.interact(r, Id::unique(("jour", d)), Sense::click());
            let fg = if on || resp.hovered() { p.text } else { p.muted };
            texte(ui, pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, &lab, if on { fb(12.5) } else { f(12.5) }, fg);
            texte(ui, pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, &n.to_string(), f(11.5), p.muted);
            if on {
                ui.painter().hline(r.left() + 10.0..=r.right() - 10.0, r.bottom(), Stroke::new(2.0, p.accent));
            }
            if resp.clicked() {
                self.jour_vu = (d != auj).then_some(d);
            }
        }
        cy + 14.0
    }

    /// Cartes en colonnes (une section par jour), dans une zone qui défile. Seules les cartes
    /// visibles sont dessinées : le placement ne dépend que des hauteurs, connues d'avance.
    fn cartes(&mut self, ui: &mut Ui) {
        let p = self.pal;
        self.rows.clear();
        if self.store.is_none() {
            return;
        }
        if self.results.is_empty() {
            let auj = chrono::Local::now().date_naive();
            let msg = if !self.query.trim().is_empty() {
                tr!("Aucun résultat.")
            } else if self.store.as_ref().is_some_and(|s| s.entries.is_empty()) {
                tr!("Rien encore : copiez quelque chose.")
            } else if self.jour_vu.is_none() && self.filter != 5 && self.jours.first().is_none_or(|d| d.0 != auj) {
                tr!("Rien de copié aujourd'hui. ← pour les jours précédents.")
            } else {
                tr!("Rien ici.")
            };
            let r = texte(ui, ui.max_rect().center_top() + vec2(0.0, 60.0), Align2::CENTER_CENTER, msg, f(14.0), p.muted);
            if self.hab.avec_image() {
                self.hab.marquer(ui.ctx(), r.expand2(vec2(14.0, 8.0)), 6.0);
            }
            return;
        }
        let w = ui.available_width();
        let n = (((w + ECART) / (COLONNE + ECART)).floor() as usize).clamp(1, 6);
        let cw = (w - ECART * (n as f32 - 1.0)) / n as f32;
        let groupe = !self.query.trim().is_empty() || self.filter == 5;
        let auj = chrono::Local::now().date_naive();
        // placement : (rect relatif, index du résultat), et titres de section
        let mut places: Vec<Rect> = vec![Rect::NOTHING; self.results.len()];
        let mut titres = Vec::new();
        let mut y = 0.0;
        for &(d, a, b) in &self.sections {
            if groupe {
                titres.push((y, d));
                y += 26.0;
            }
            let hauts: Vec<f32> = self.infos[a..b].iter().map(|i| i.1).collect();
            let (pos, total) = cartes::colonnes(&hauts, n, ECART);
            for (k, (c, cy)) in pos.into_iter().enumerate() {
                places[a + k] = Rect::from_min_size(pos2(c as f32 * (cw + ECART), y + cy), vec2(cw, hauts[k]));
            }
            y += total + 22.0;
        }
        let total = (y - 22.0).max(0.0) + 8.0;
        let mut clic = None;
        let mut double = None;
        let mut glisse = None;
        let mut agrandir = None;
        let mods = ui.input(|i| i.modifiers);
        let defile = std::mem::take(&mut self.scroll_to_sel);
        egui::ScrollArea::vertical().auto_shrink([false, false]).id_salt(("fil", self.results_key.3, self.filter)).show(ui, |ui| {
            let (zone, _) = ui.allocate_exact_size(vec2(w, total), Sense::hover());
            let o = zone.min.to_vec2();
            // seulement si la carte choisie sort de la zone visible (sinon défilement animé pour rien)
            if let Some(r) = places.get(self.sel).map(|r| r.translate(o)).filter(|r| defile && !ui.clip_rect().contains_rect(*r)) {
                ui.scroll_to_rect(r, None);
            }
            for (ty, d) in &titres {
                let t = if groupe { cartes::titre_jour(*d, auj).to_uppercase() } else { String::new() };
                let r = texte(ui, pos2(zone.left(), zone.top() + ty + 10.0), Align2::LEFT_CENTER, &t, fb(11.0), p.muted);
                if self.hab.avec_image() {
                    self.hab.marquer(ui.ctx(), r.expand2(vec2(8.0, 4.0)).intersect(ui.clip_rect()), 4.0);
                }
            }
            let vis = ui.clip_rect();
            for (i, base) in places.iter().enumerate() {
                let base = base.translate(o);
                if !base.expand(8.0).intersects(vis) {
                    continue;
                }
                let id = self.results[i];
                let resp = ui.interact(base, Id::unique(("carte", id)), Sense::click_and_drag());
                let lift = anim::soulever(ui, &resp, 2.0);
                let r = base.translate(vec2(0.0, lift));
                let hov = anim::t(ui.ctx(), resp.id.with("b"), resp.hovered());
                let sel = i == self.sel || self.multi.contains(&id);
                self.rows.push(r);
                if self.hab.avec_image() {
                    self.hab.marquer(ui.ctx(), r.intersect(vis), RAYON);
                }
                self.carte(ui, i, r, sel, hov);
                // agrandir : petit bouton au survol (ou sur la carte choisie)
                if resp.hovered() || i == self.sel {
                    let b = Rect::from_min_size(pos2(r.right() - 62.0, r.top() + 9.0), vec2(22.0, 20.0));
                    let rb = ui.interact(b, Id::unique(("agrandir", id)), Sense::click()).on_hover_text(tr!("Ouvrir en grand (Espace)"));
                    anim::fond(ui, b, &rb, false, p.hover_bg, p.hover_bg, cr(5.0));
                    icons::paint(ui.painter(), b.shrink(4.0), Icon::Fullscreen, if rb.hovered() { p.accent } else { p.muted });
                    if rb.clicked() {
                        agrandir = Some(i);
                        continue;
                    }
                }
                if resp.drag_started() {
                    glisse = Some(id);
                }
                if resp.clicked() {
                    clic = Some(i);
                }
                if resp.double_clicked() {
                    double = Some(i);
                }
            }
        });
        if let Some(i) = agrandir {
            self.sel = i;
            self.multi.clear();
            self.detail = true;
        }
        if let Some(i) = clic {
            let id = self.results[i];
            if mods.command {
                if self.multi.is_empty() {
                    if let Some(&cur) = self.results.get(self.sel) {
                        self.multi.push(cur);
                    }
                }
                if let Some(k) = self.multi.iter().position(|x| *x == id) {
                    self.multi.remove(k);
                } else {
                    self.multi.push(id);
                }
            } else if mods.shift {
                let (a, b) = (self.sel.min(i), self.sel.max(i));
                self.multi = self.results[a..=b].to_vec();
            } else {
                self.multi.clear();
            }
            self.sel = i;
        }
        if let Some(id) = glisse {
            let ids = if self.multi.contains(&id) { self.multi.clone() } else { vec![id] };
            self.start_drag(&ids);
        }
        if let Some(i) = double {
            self.sel = i;
            self.run_command("copier");
        }
    }

    /// Une carte : en-tête (genre, heure, numéro Alt+n), puis le contenu selon le genre.
    fn carte(&mut self, ui: &Ui, i: usize, r: Rect, sel: bool, hov: f32) {
        let p = self.pal;
        let (g, _, d, pos) = self.infos[i];
        let Some(st) = self.store.as_ref() else { return };
        let Some(e) = st.entries.get(pos) else { return };
        let (fill, bord) = self.fond_carte(sel, hov);
        ui.painter().rect(r, cr(RAYON), fill, bord, StrokeKind::Inside);
        // en-tête
        let hy = r.top() + 20.0;
        icons::paint(ui.painter(), Rect::from_center_size(pos2(r.left() + 22.0, hy), vec2(15.0, 15.0)), icone_genre(g), p.accent);
        texte(ui, pos2(r.left() + 38.0, hy), Align2::LEFT_CENTER, nom_carte(g, e), fb(12.0), p.text);
        let mut qx = r.right() - 14.0;
        if i < 9 {
            let b = texte(ui, pos2(r.right() - 14.0, hy), Align2::RIGHT_CENTER, &(i + 1).to_string(), fb(12.0), p.muted);
            qx = b.left() - 10.0;
        }
        let auj = chrono::Local::now().date_naive();
        let quand = if d == auj {
            tr!("il y a {t}", t = socle::ui::ago((now() - e.t) as f32))
        } else {
            chrono::DateTime::from_timestamp(e.t, 0).map(|t| t.with_timezone(&chrono::Local).format("%H:%M").to_string()).unwrap_or_default()
        };
        // le bouton « agrandir » prend la place de l'heure au survol
        if !(hov > 0.01 || i == self.sel) {
            let q = texte(ui, pos2(qx, hy), Align2::RIGHT_CENTER, &quand, f(11.5), p.muted);
            if e.pinned {
                icons::paint(ui.painter(), Rect::from_center_size(pos2(q.left() - 10.0, hy), vec2(13.0, 13.0)), Icon::Pin, p.accent);
            }
        } else if e.pinned {
            icons::paint(ui.painter(), Rect::from_center_size(pos2(r.right() - 72.0, hy), vec2(13.0, 13.0)), Icon::Pin, p.accent);
        }
        let body = Rect::from_min_max(pos2(r.left() + 16.0, r.top() + 38.0), pos2(r.right() - 16.0, r.bottom() - 12.0));
        let revele = self.revealed.contains(&e.id);
        let q = self.query.trim();
        let mono = |t: f32| FontId::monospace(t);
        // texte sur `lignes` lignes au plus, surligné pendant une recherche (sur une ligne)
        let paragraphe = |ui: &Ui, pos: Pos2, t: &str, taille: f32, lignes: usize| {
            if !q.is_empty() {
                let gal = socle::ui::highlighted(ui, &super::one_line(t), q, f(taille), p.text, p.accent, body.width());
                ui.painter().galley(pos, gal, p.text);
                return;
            }
            let court: String = super::one_line(t).chars().take(400).collect();
            let mut job = egui::text::LayoutJob::simple(court, f(taille), p.text, body.width());
            job.wrap.max_rows = lignes;
            job.wrap.break_anywhere = false;
            let gal = ui.painter().layout_job(job);
            ui.painter().galley(pos, gal, p.text);
        };
        match g {
            Genre::Lien => {
                let dom = cartes::domaine(&e.text);
                let gd = socle::ui::trunc(ui, dom, fb(12.5), p.muted, body.width());
                ui.painter().galley(pos2(body.left(), body.top() + 11.0 - gd.size().y / 2.0), gd, p.muted);
                paragraphe(ui, pos2(body.left(), body.top() + 28.0), &e.text, 13.5, 2);
            }
            Genre::Commande => {
                let cb = Rect::from_min_size(body.min + vec2(0.0, 2.0), vec2(body.width(), 32.0));
                ui.painter().rect_filled(cb, cr(8.0), if self.hab.avec_image() { p.soft } else { p.code });
                let coul = p.text;
                let t = e.text.trim();
                let t = t.strip_prefix("$ ").unwrap_or(t);
                let gal = socle::ui::trunc(ui, &format!("$ {t}"), mono(12.5), coul, cb.width() - 20.0);
                ui.painter().galley(pos2(cb.left() + 10.0, cb.center().y - gal.size().y / 2.0), gal, coul);
            }
            Genre::Image => {
                let ir = Rect::from_min_size(body.min, vec2(body.width(), 118.0));
                let thumb = if let Some(t) = self.thumbs.get(&e.id) {
                    t.clone()
                } else {
                    self.thumbs.insert(e.id, None);
                    let _ = self.thumb_tx.send(e.id);
                    None
                };
                match thumb {
                    Some(t) => {
                        // rognée au format de la carte
                        let s = t.size_vec2();
                        let (ra, ta) = (ir.width() / ir.height(), s.x / s.y);
                        let uv = if ta > ra {
                            let w = ra / ta;
                            Rect::from_min_max(pos2(0.5 - w / 2.0, 0.0), pos2(0.5 + w / 2.0, 1.0))
                        } else {
                            let h = ta / ra;
                            Rect::from_min_max(pos2(0.0, 0.5 - h / 2.0), pos2(1.0, 0.5 + h / 2.0))
                        };
                        egui::Image::new((t.id(), ir.size())).uv(uv).corner_radius(cr(4.0)).paint_at(ui, ir);
                    }
                    None => {
                        ui.painter().rect_filled(ir, cr(4.0), p.soft);
                        icons::paint(ui.painter(), Rect::from_center_size(ir.center(), vec2(26.0, 26.0)), Icon::Image, p.muted);
                    }
                }
                let ly = ir.bottom() + 15.0;
                texte(ui, pos2(body.left(), ly), Align2::LEFT_CENTER, &format!("{} × {}", e.w, e.h), f(12.0), p.muted);
                if !e.text.trim().is_empty() {
                    texte(ui, pos2(body.right(), ly), Align2::RIGHT_CENTER, tr!("texte reconnu"), f(12.0), p.muted);
                }
            }
            Genre::Secret if !revele => {
                texte(ui, pos2(body.left(), body.top() + 10.0), Align2::LEFT_CENTER, "••••••••••••••••", fb(15.0), p.muted);
                texte(ui, pos2(body.left(), body.top() + 31.0), Align2::LEFT_CENTER, tr!("Secret masqué · Ctrl+R révéler"), f(12.0), p.muted);
            }
            Genre::Secret | Genre::Texte => paragraphe(ui, body.min, &e.text, 14.0, if r.height() > 100.0 { 3 } else { 2 }),
            Genre::Fichier => {
                let mut l = e.text.lines();
                let premier = l.next().unwrap_or("");
                let autres = l.count();
                let chemin = std::path::Path::new(premier);
                let nom = chemin.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| premier.to_string());
                let dossier = chemin.parent().map(|d| d.display().to_string()).unwrap_or_default();
                icons::paint(ui.painter(), Rect::from_center_size(pos2(body.left() + 11.0, body.top() + 16.0), vec2(22.0, 22.0)), icone_fichier(&nom), p.accent);
                let gn = if q.is_empty() { socle::ui::trunc(ui, &nom, fb(13.5), p.text, body.width() - 32.0) } else { socle::ui::highlighted(ui, &nom, q, fb(13.5), p.text, p.accent, body.width() - 32.0) };
                ui.painter().galley(pos2(body.left() + 32.0, body.top() + 8.0 - gn.size().y / 2.0), gn, p.text);
                let sous = if autres > 0 { format!("{dossier}  ·  {}", tr!("+{n} autre|+{n} autres", n = autres)) } else { dossier };
                let gd = socle::ui::trunc(ui, &sous, f(12.0), p.muted, body.width() - 32.0);
                ui.painter().galley(pos2(body.left() + 32.0, body.top() + 27.0 - gd.size().y / 2.0), gd, p.muted);
            }
            Genre::Json => {
                let vert = p.text;
                for (j, l) in cartes::json_lignes(&e.text, 4).iter().enumerate() {
                    let accolade = matches!(l.trim(), "{" | "}" | "[" | "]" | "}," | "],");
                    let gal = socle::ui::trunc(ui, l, mono(12.5), if accolade { p.muted } else { vert }, body.width());
                    ui.painter().galley(pos2(body.left(), body.top() + j as f32 * 18.0), gal, vert);
                }
            }
        }
    }

    /// Ligne de raccourcis, état de l'enregistrement et messages.
    fn pied(&mut self, ui: &mut Ui, s: Rect) {
        let p = self.pal;
        let y = s.bottom() - 18.0;
        let (lx, rx) = (s.left() + MARGE, s.right() - MARGE);
        let etat = if self.paused { (tr!("enregistrement en pause"), p.del) } else { (tr!("enregistrement actif"), p.muted) };
        let er = texte(ui, pos2(rx, y), Align2::RIGHT_CENTER, etat.0, f(12.0), etat.1);
        let mut x = er.left() - 14.0;
        if self.multi.len() > 1 {
            let m = texte(ui, pos2(x, y), Align2::RIGHT_CENTER, &tr!("{n} sélectionnée|{n} sélectionnées", n = self.multi.len()), fb(12.0), p.accent);
            x = m.left() - 14.0;
        }
        // message (toast) à gauche de l'état, sinon les raccourcis
        if self.toasts.current().is_some() {
            let zone = Rect::from_min_max(pos2(lx, y - 12.0), pos2(x, y + 12.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(zone).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| self.toasts.ui(ui, &p));
        } else {
            let aide = tr!("Entrée copier · Espace agrandir · Alt+1…9 copier la carte · ← → jours · glisser vers une appli · Ctrl+P épingler · Suppr · Ctrl+K commandes · F1 aide");
            let g = socle::ui::trunc(ui, aide, f(12.0), p.muted, x - lx);
            ui.painter().galley(pos2(lx, y - g.size().y / 2.0), g, p.muted);
        }
    }

    pub(super) fn keys(&mut self, ctx: &egui::Context) {
        let n = self.results.len();
        let vide = self.query.is_empty();
        // Suppr appartient au champ de recherche tant qu'il contient du texte
        let can_del = vide;
        let (down, up, enter, esc, del, pgd, pgu) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
                can_del && i.consume_key(Modifiers::NONE, Key::Delete),
                i.consume_key(Modifiers::NONE, Key::PageDown),
                i.consume_key(Modifiers::NONE, Key::PageUp),
            )
        });
        // jours : ← → quand la recherche est vide (le curseur n'a rien à parcourir), Alt+← → toujours
        let jour_ok = !self.detail && self.query.trim().is_empty() && self.filter != 5;
        let (avant, apres, espace, grand) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::ALT, Key::ArrowLeft) || (jour_ok && vide && i.consume_key(Modifiers::NONE, Key::ArrowLeft)),
                i.consume_key(Modifiers::ALT, Key::ArrowRight) || (jour_ok && vide && i.consume_key(Modifiers::NONE, Key::ArrowRight)),
                (vide || self.detail) && i.consume_key(Modifiers::NONE, Key::Space),
                i.consume_key(Modifiers::SHIFT, Key::Enter),
            )
        });
        if jour_ok && avant {
            self.changer_jour(true);
        }
        if jour_ok && apres {
            self.changer_jour(false);
        }
        if espace || grand {
            self.run_command("agrandir");
        }
        if down && self.sel + 1 < n {
            self.sel += 1;
            self.scroll_to_sel = true;
        }
        if up && self.sel > 0 {
            self.sel -= 1;
            self.scroll_to_sel = true;
        }
        if pgd {
            self.sel = (self.sel + 10).min(n.saturating_sub(1));
            self.scroll_to_sel = true;
        }
        if pgu {
            self.sel = self.sel.saturating_sub(10);
            self.scroll_to_sel = true;
        }
        if enter {
            self.run_command("copier");
        }
        if esc {
            if self.detail {
                self.detail = false;
            } else if self.multi.is_empty() {
                self.out.hide = true
            } else {
                self.multi.clear()
            }
        }
        // Alt+1…9 : copier la n-ième carte affichée
        let nums = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        if let Some(k) = nums.iter().position(|k| ctx.input_mut(|i| i.consume_key(Modifiers::ALT, *k))) {
            if let Some(&id) = self.results.get(k) {
                self.sel = k;
                self.multi.clear();
                self.copy_entry(id, None);
            }
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::C)) {
            self.run_command("ocr");
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::E)) {
            self.run_command("explorer");
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::T)) {
            self.run_command("premier_plan");
        }
        if del {
            self.run_command("supprimer");
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::P)) {
            self.run_command("epingler");
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::R)) {
            self.run_command("reveler");
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            self.help = true;
        }
    }

    /// Aperçu en grand de l'entrée choisie : texte complet, ou image + texte reconnu, et actions.
    fn draw_detail(&mut self, ctx: &egui::Context) {
        let Some(e) = self.selected().cloned() else {
            self.detail = false;
            return;
        };
        let op = self.opaque;
        let ecran = ctx.content_rect();
        let fond = egui::Area::new(Id::unique("detail-fond")).order(egui::Order::Middle).fixed_pos(ecran.min).fade_in(false).show(ctx, |ui| {
            let (r, resp) = ui.allocate_exact_size(ecran.size(), Sense::click());
            ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_black_alpha(if op.dark { 140 } else { 90 }));
            resp.clicked()
        });
        if fond.inner {
            self.detail = false;
            return;
        }
        let pr = ecran.shrink2(vec2(36.0, 26.0));
        let g = cartes::genre(&e);
        egui::Area::new(Id::unique("detail")).order(egui::Order::Foreground).fixed_pos(pr.min).fade_in(false).show(ctx, |ui| {
            egui::Frame::new()
                .fill(op.surface)
                .stroke(Stroke::new(1.0, op.border))
                .corner_radius(cr(10.0))
                .inner_margin(egui::Margin::same(22))
                .show(ui, |ui| {
                    let inner = pr.shrink(22.0);
                    ui.set_min_size(inner.size());
                    ui.set_max_size(inner.size());
                    self.contenu_detail(ui, &e, g, inner);
                });
        });
    }

    fn contenu_detail(&mut self, ui: &mut Ui, e: &Entry, g: Genre, r: Rect) {
        let p = self.opaque;
        // titre et méta
        let titre = texte(ui, pos2(r.left(), r.top() + 16.0), Align2::LEFT_CENTER, nom_carte(g, e), FontId::new(26.0, theme::display()), p.text);
        icons::paint(ui.painter(), Rect::from_center_size(pos2(titre.right() + 18.0, r.top() + 16.0), vec2(20.0, 20.0)), icone_genre(g), p.accent);
        let fermer = Rect::from_center_size(pos2(r.right() - 14.0, r.top() + 14.0), vec2(28.0, 28.0));
        let rf = ui.interact(fermer, Id::unique("detail-fermer"), Sense::click()).on_hover_text(tr!("Fermer (Échap)"));
        anim::fond(ui, fermer, &rf, false, p.hover_bg, p.hover_bg, cr(8.0));
        icons::paint(ui.painter(), fermer.shrink(7.0), Icon::Close, p.muted);
        if rf.clicked() {
            self.detail = false;
        }
        let when = chrono::DateTime::from_timestamp(e.created, 0).map(|d| d.with_timezone(&chrono::Local).format(tr!("%d/%m/%Y %H:%M")).to_string()).unwrap_or_default();
        let mut meta = format!("{when}  ·  {}", src_label(&e.src));
        if e.kind == Kind::Image {
            meta += &format!("  ·  {} × {}", e.w, e.h);
        }
        let taille = super::human(e.size);
        if !taille.is_empty() {
            meta += &format!("  ·  {taille}");
        }
        texte(ui, pos2(r.left(), r.top() + 46.0), Align2::LEFT_CENTER, &meta, f(12.5), p.muted);

        let corps = Rect::from_min_max(pos2(r.left(), r.top() + 66.0), pos2(r.right(), r.bottom() - 54.0));
        let revele = self.revealed.contains(&e.id);
        ui.scope_builder(egui::UiBuilder::new().max_rect(corps).layout(egui::Layout::top_down(egui::Align::Min)), |ui| match e.kind {
            Kind::Image => self.corps_image(ui, e, corps),
            _ if e.secret && !revele => {
                ui.add_space(20.0);
                ui.label(egui::RichText::new(tr!("•••••••••••••••• — secret masqué. Ctrl+R ou l'œil pour l'afficher.")).color(p.muted));
            }
            _ => {
                egui::Frame::new().fill(p.code).corner_radius(cr(12.0)).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    egui::ScrollArea::both().id_salt("detail-texte").auto_shrink([false, false]).show(ui, |ui| {
                        let shown: String = e.text.chars().take(100_000).collect();
                        ui.add(egui::Label::new(egui::RichText::new(shown).monospace().size(13.0).color(p.text)).selectable(true).wrap_mode(egui::TextWrapMode::Wrap));
                    });
                });
            }
        });

        // actions
        let ar = Rect::from_min_max(pos2(r.left(), r.bottom() - 38.0), r.max);
        let mut cmd = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(ar).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let multi = self.multi.len() > 1;
            if bouton(ui, &p, Icon::Copy, if multi { tr!("Copier la sélection") } else { tr!("Copier") }, true, false).clicked() {
                cmd = Some("copier");
            }
            if e.kind == Kind::Text && !e.secret {
                let rc = bouton(ui, &p, Icon::Convert, tr!("Copier en…"), false, false);
                egui::Popup::menu(&rc).show(|ui| {
                    for t in transform::Transform::ALL {
                        if ui.button(t.label()).clicked() {
                            self.copy_entry(e.id, Some(t));
                            ui.close();
                        }
                    }
                });
            }
            if e.kind == Kind::Image && bouton(ui, &p, Icon::Edit, tr!("Annoter"), false, false).clicked() {
                cmd = Some("annoter");
            }
            if bouton(ui, &p, Icon::Pin, if e.pinned { tr!("Désépingler") } else { tr!("Épingler") }, false, e.pinned).clicked() {
                cmd = Some("epingler");
            }
            if e.secret && bouton(ui, &p, Icon::Eye, if self.revealed.contains(&e.id) { tr!("Masquer") } else { tr!("Révéler") }, false, false).clicked() {
                cmd = Some("reveler");
            }
            if e.kind == Kind::Image && !e.text.trim().is_empty() && bouton(ui, &p, Icon::TextFile, tr!("Copier le texte"), false, false).on_hover_text("Ctrl+Maj+C").clicked() {
                cmd = Some("ocr");
            }
            let look = icons::Look::tool(&p);
            if App::file_of(e).is_some() && icons::button(ui, Icon::Folder, 34.0, look, tr!("Afficher dans l'explorateur (Ctrl+E)")).clicked() {
                cmd = Some("explorer");
            }
            if icons::button(ui, Icon::Pin, 34.0, if self.on_top { icons::Look::active(&p) } else { look }, tr!("Garder au premier plan (Ctrl+T)")).clicked() {
                cmd = Some("premier_plan");
            }
            if icons::button(ui, Icon::Trash, 34.0, look, tr!("Supprimer (Suppr)")).clicked() {
                cmd = Some("supprimer");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(egui::RichText::new(tr!("Entrée copier · ↑↓ entrée voisine · Échap fermer")).size(12.0).color(p.muted));
            });
        });
        if let Some(c) = cmd {
            self.run_command(c);
        }
    }

    fn corps_image(&mut self, ui: &mut Ui, e: &Entry, corps: Rect) {
        let p = self.opaque;
        if self.preview.as_ref().is_none_or(|p| p.0 != e.id) && self.preview_wanted != e.id {
            self.preview_wanted = e.id;
            self.preview = None;
            let (dir, wake, id) = (self.dir.clone(), self.wake.clone(), e.id);
            std::thread::spawn(move || {
                if let Ok(st) = crate::store::ImageReader::new(&dir) {
                    if let Ok((rgba, w, h)) = st.load(id) {
                        wake(super::Job::Preview(id, rgba, w, h));
                    }
                }
            });
        }
        let texte_ocr = !e.text.trim().is_empty();
        let ocr_h = if texte_ocr || (!e.ocr_done && self.s.ocr) { 132.0 } else { 0.0 };
        let zone = Rect::from_min_max(corps.min, pos2(corps.right(), corps.bottom() - ocr_h - if ocr_h > 0.0 { 12.0 } else { 0.0 }));
        match self.preview.as_ref().filter(|p| p.0 == e.id) {
            Some((_, tex)) => {
                let s = tex.size_vec2();
                let k = (zone.width() / s.x).min(zone.height() / s.y).min(1.0);
                let ir = Rect::from_min_size(pos2(zone.center().x - s.x * k / 2.0, zone.top()), s * k);
                egui::Image::new((tex.id(), ir.size())).corner_radius(cr(4.0)).paint_at(ui, ir);
            }
            None => {
                ui.painter().rect_filled(zone, cr(12.0), p.soft);
            }
        }
        if ocr_h > 0.0 {
            let or = Rect::from_min_max(pos2(corps.left(), corps.bottom() - ocr_h), corps.max);
            ui.painter().rect_filled(or, cr(12.0), p.code);
            texte(ui, pos2(or.left() + 16.0, or.top() + 18.0), Align2::LEFT_CENTER, tr!("TEXTE RECONNU"), fb(10.5), p.muted);
            if texte_ocr {
                texte(ui, pos2(or.right() - 16.0, or.top() + 18.0), Align2::RIGHT_CENTER, tr!("Ctrl+Maj+C copier le texte"), f(11.5), p.accent);
                let tr_ = Rect::from_min_max(pos2(or.left() + 16.0, or.top() + 34.0), pos2(or.right() - 16.0, or.bottom() - 10.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(tr_), |ui| {
                    egui::ScrollArea::vertical().id_salt("ocr").auto_shrink([false, false]).show(ui, |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&e.text).monospace().size(12.0).color(p.text)).selectable(true).wrap_mode(egui::TextWrapMode::Wrap));
                    });
                });
            } else {
                texte(ui, pos2(or.left() + 16.0, or.top() + 46.0), Align2::LEFT_CENTER, tr!("Lecture du texte en cours…"), f(12.5), p.muted);
            }
        }
    }

    /// Fenêtre « Apparence » (onglet commun du socle) : fond, flou, accent, animations. Déposer
    /// une image sur la fenêtre n'est pris qu'ici (ailleurs, un dépôt pourrait venir d'une carte
    /// glissée depuis Mémoire elle-même, dont l'image est privée).
    fn draw_apparence(&mut self, ctx: &egui::Context) {
        let op = self.opaque;
        let m = socle::ui::modal(ctx, "apparence", &op, 660.0, 40.0, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.add_space(8.0);
                ui.label(egui::RichText::new(tr!("Apparence")).font(FontId::new(22.0, theme::display())).color(op.text));
            });
            ui.add_space(10.0);
            egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 0)).show(ui, |ui| {
                self.hab.reglages(ui); // thème (sombre, clair, comme Windows) en premier
            });
        });
        if m.close {
            self.apparence = false;
            self.focus_search = true;
        }
    }
}
