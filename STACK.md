# Mémoire — stack technique (v0.5.1)

## 1. But et direction
Presse-papiers à mémoire longue + capture d'écran, avec OCR local. Remplace Win+V (sans le désactiver) et l'outil Capture. Tout reste local et chiffré.

## 2. Stack
Rust 2024 (rustc 1.99), egui 0.37 + winit 0.30 + softbuffer + `hdrshot-egui-backend` (rendu CPU, comme l'Explorateur et Vigie), `socle` v0.2.2 (ui, settings, crash, instance, testmode, i18n, habillage), `windows-sys` 0.61 (presse-papiers, raccourcis, zone de notification, GDI, DPAPI, registre), `windows` 0.62 (WinRT `Windows.Media.Ocr`), `chacha20poly1305` 0.10, `chrono` 0.4, `image` (PNG).

## 3. Architecture
| Fichier | Rôle |
|---|---|
| `main.rs` | boucle winit, fenêtre cachée/affichée, capture sur un thread, CLI `--stats-semaine`, démarrage avec Windows |
| `watch.rs` | thread de veille : fenêtre cachée, `AddClipboardFormatListener`, `RegisterHotKey`, icône et menu de la zone de notification, `SetWinEventHook` (premier plan), effacement des secrets à 30 s |
| `clip.rs` | lecture/écriture du presse-papiers (texte, DIB, CF_HDROP), formats d'exclusion |
| `store.rs` | journal chiffré en ajout seul, dédoublonnage, rétention, images PNG chiffrées, statistiques |
| `crypt.rs` | clé protégée par DPAPI + ChaCha20-Poly1305 |
| `app.rs` | état de l'interface : filtrage par jour et recherche (`socle::fuzzy`), actions, Ctrl+K, éditeur d'annotation ; thread OCR en priorité basse |
| `app/fil.rs` | dessin de l'historique : en-tête, filtres, jour affiché, cartes en colonnes, aperçu en grand, fenêtre Apparence |
| `cartes.rs` | genre d'une carte (lien, commande, image, secret, JSON, fichier, texte), hauteur, placement en colonnes, jours et dates traduites |
| `capture.rs` | image figée du bureau virtuel (BitBlt), overlay GDI de sélection (zone, fenêtre, écran) |
| `drag.rs` | glisser-déposer OLE : objet de données du shell (`SHCreateDataObject`) avec CF_UNICODETEXT et CF_HDROP, `SHDoDragDrop` |
| `annotate.rs` | flèche, cadre, flou (pixellisation) |
| `ocr.rs` | `Windows.Media.Ocr`, fr + en, tuiles si l'image dépasse la taille maximale |
| `secrets.rs`, `transform.rs` | détection des secrets, coller transformé |
| `lang/en.txt` | anglais (la clé est le texte français, `tr!`) ; le test `anglais_complet` refuse un texte sans traduction |

Threads : interface, veille (messages Win32), OCR (`THREAD_MODE_BACKGROUND_BEGIN`), capture (un par capture), chargement d'aperçu (ponctuel).

## 4. Direction artistique
Mise en page « Fil » (maquette A, `C:\Dev\maquettes\memoire\`), **mêmes mesures que son code** (`socle/examples/maquettes.rs`, `memoire_fil` : marge 40, titre 34, recherche 48 de haut rayon 14, filtres en pastilles 30 rayon 15, cartes rayon 14 écart 14 avec ombre noire, numéro Alt+n en pastille, capture en pilule ; vérifié au pixel sur la maquette à l'échelle 1,25), textes réduits au nécessaire (icône + infobulle), tons beiges de la maquette B, d'abord allégée à la demande de l'utilisateur (pas de halo, pas d'ombre colorée, pas de pastilles partout, verre seulement là où il structure) :
- grand titre « Mémoire » en Segoe UI Black (`theme::install_display`), gras Segoe UI Bold pour les libellés ; compteur réel (« 25 entrées · chiffrées sur ce PC ») ; bouton Capture, seul aplat d'accent de l'en-tête ;
- recherche pleine largeur ; filtres en onglets texte soulignés, avec leur nombre ; jour affiché (« Aujourd'hui · vendredi 11 décembre ») avec ‹ › et les jours récents cliquables (nombre d'entrées) ;
- cartes par genre en colonnes (hauteur selon le contenu : image 196, JSON 132, lien 116, texte long 120, sinon 88), aplat net + liseré fin, rayon 8, soulèvement de 2 px au survol, numéro Alt+1…9 en simple chiffre ;
- un seul accent : ambre de l'identité (`identite::MEMOIRE`, #8A5A00 en clair, #F5B83D en sombre), ou tiré de l'image si un fond d'image est choisi ; le reste en neutres : crème du socle en clair, **brun nuit chaud** (#14110D / #1E1914) en sombre, gardés aussi sur un fond d'image (surfaces translucides aux mêmes tons) ;
- fond **uni** par défaut (on y voit des données privées) ; fond d'image en option (Apparence) : en-tête, chaque carte et pied sont des plaques de verre séparées, l'image se voit entre elles (le verre lui-même est teinté par le socle : bleu nuit en sombre, sous les surfaces brunes) ;
- curseur de texte fixe (un curseur qui clignote redessinerait deux fois par seconde).
Icônes `socle::icons`, annotations en rouge `#E53B3B`, cadre de sélection `#6FA8FF`.

- **Personnalisation** (0.6.0, socle 0.3.0) : Réglages sur deux colonnes qui défilent (fond | texte, densité, coins, nuit, thèmes, fenêtre, raccourcis). Marges et écart des cartes × `hab.densite()` ; hauteur des cartes × taille du texte (images : +40 à 130 %) + 20 × (densité − 1), en-tête et corps décalés pareil ; rayon des cartes, de la recherche et du verre = `hab.arrondi()` (14 par défaut, comme avant). Mesuré le 12/12 (machine chargée, 3 essais alternés, médiane) : 1re image 228 → 124 ms (bruit), CPU au repos 0 → 0, RAM 22,4 → 22,4 Mo, exe 10,28 → 10,67 Mo.
- **Raccourcis** (0.6.0) : historique, secours, capture dans l'éditeur commun du socle ; toujours `RegisterHotKey` (thread de veille), repris aussitôt (`watch::reconfigurer`) et suspendus pendant la saisie (`watch::suspendre`). Un ancien réglage que l'éditeur ne lit pas (Win+…, Impr) reste actif et s'affiche « — ».

## 5. Conventions
- Données : `%LOCALAPPDATA%\Memoire\` (`cle.bin`, `journal.bin`, `img\*.bin`, `stats.json`, `glisser\` : PNG temporaires des glisser-déposer, vidé à chaque démarrage). `MEMOIRE_DIR` les remplace (tests).
- Réglages : `%APPDATA%\Memoire\settings.json`. Ils couvrent les raccourcis, `laisser_raccourci` (les exe pour lesquels Alt+V est laissé à l'app), `apps_exclues`, la rétention (183 jours pour le texte, 92 pour les images, 2048 Mo), `demarrage_windows`, `effacer_secrets_30s`, `ocr`, `fermer_apres_copie` (faux : la fenêtre reste ouverte après une copie) et `langue` (`fr`, `en`, ou vide = langue de Windows ; aussi dans Ctrl+K).
- Démarrage avec Windows : la valeur `Memoire` dans `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, qui lance `"<exe>" --demarrage`.
- Ressource de version `MemoireCli = "stats-semaine"`, que Bilan peut lire avant d'appeler l'exe.
- En mode test (`SOCLE_TEST=1`), l'app ne pose ni veille du presse-papiers, ni raccourcis, ni icône, ni entrée dans le registre, et ne fait pas de capture.

## 6. Fonctionnalités
L'historique s'ouvre avec Alt+V, ou avec le raccourci de secours si Alt+V est pris. On y trouve les filtres Tout, Texte, Liens, Images, Fichiers et Épinglés, la recherche floue et les touches ↑↓, Entrée (copie, toast « Copié », la fenêtre reste ouverte), Alt+1…9 (copier la n-ième ligne), Ctrl+clic / Maj+clic (multi-sélection : textes fusionnés, ou fichiers), Ctrl+P, Suppr, Ctrl+R (révéler un secret), Ctrl+Maj+C (texte d'une image), Ctrl+E (afficher dans l'explorateur), Ctrl+T (premier plan), Ctrl+K et F1. Glisser une ligne vers une app : texte, chemin(s) de fichier, ou image en PNG. La fenêtre se ferme avec Échap, le raccourci ou l'icône (qui la ramène devant si elle est restée derrière d'autres fenêtres) ; elle reste ouverte quand on clique ailleurs, sauf avec l'option « Fermer en perdant le focus » (`fermer_perte_focus`, faux par défaut ; Réglages et Ctrl+K), jamais au premier plan.
Vue par défaut : les entrées **du jour** (dernière utilisation), en cartes. ← → (recherche vide) ou Alt+← → changent de jour, les jours récents se cliquent ; la recherche porte sur **tout l'historique** et regroupe les résultats par jour ; « Épinglés » montre les épingles de tous les jours. Espace, Maj+Entrée ou l'icône d'une carte ouvrent l'**aperçu en grand** (texte complet, ou image + texte reconnu ; Copier, Copier en…, Annoter, Épingler, Révéler, Copier le texte, explorateur, premier plan, supprimer ; ↑↓ passe à l'entrée voisine, Échap ferme). Annoter ouvre une image de l'historique dans l'éditeur de capture (le résultat est une nouvelle entrée).
Les images ont une miniature (cache chiffré `img*.t.bin`, 360 px) dans leur carte. Les aperçus au survol de la v0.3 sont remplacés par les cartes et l'aperçu en grand.
Réglages (roue de l'en-tête, ou Ctrl+K) : Apparence : onglet commun du socle (fond uni, image, dossier, fond d'écran Windows, Spotlight ; flou, opacité du verre jusqu'à 0 %, accent, animations), puis Fenêtre (fermer en perdant le focus, fermer après une copie) ; thème **Sombre / Clair / Comme Windows** (en premier dans Apparence, et dans Ctrl+K ; « Comme Windows » suit Windows en direct). L'ancien réglage `sombre` (avant 0.4.1) devient une fois `apparence.theme`. Glisser une image sur la fenêtre n'est accepté que pendant qu'Apparence est ouverte (ailleurs, un dépôt pourrait venir d'une carte de Mémoire elle-même, donc d'une image privée), et la fenêtre ne se ferme pas en perdant le focus tant qu'Apparence est ouverte. Fonds préparés en cache dans `%LOCALAPPDATA%\Memoire\fonds` (`MemoireTest` en mode test).
Capture avec Ctrl+Maj+S. Dans l'overlay, F choisit une fenêtre, E un écran et R une zone. L'éditeur propose les outils A, R et B, ainsi que Ctrl+Z, Entrée, Ctrl+S et Échap.

Mesuré (mode test, journal de démo de 25 entrées dont 3 images, machine chargée par d'autres programmes, essais alternés avec la version précédente, médianes) : voir le tableau ci-dessous. OCR d'une image 1920 × 1080 en ~170 ms. 38 tests (dont `historique_en_colonne`, le bug de la v0.1.0 : une seule entrée visible ; `jours_et_recherche`).

| | v0.3.1 | v0.4.0 | v0.4.1 | v0.5.0 |
|---|---|---|---|---|
| 1re image, fond uni (médiane de 5, alternés 0.4.0 / 0.4.1) | 65,8 ms | 107 ms* | 122 ms* | 83,5 ms (0.4.1 : 88,4 ms, mêmes essais alternés, médiane de 3) |
| 1re image, fond d'image (médiane de 3, alternés) | — | 78 ms* | 75 ms* | 98 à 123 ms (0.4.1 : 82 à 97 ms, 2 essais, opacité 0 %) |
| CPU au repos (15 s), uni et image | 0 ms | 0 ms | 0 ms | 0 ms |
| RAM privée (fond uni) | 20,8 Mo | 21,1 Mo | 22,3 Mo | 21,5 Mo |
| RAM privée (fond d'image, 1 400 × 900) | — | 27 à 28 Mo | 27 à 28 Mo | 24 Mo |
| Exe | 6,85 Mo | 10,15 Mo (décodeurs d'images de la feature `habillage`) | 10,15 Mo | 10,24 Mo |

\* v0.4.1 mesurée sur une machine plus chargée qu'à la v0.4.0 (les deux versions y varient de 97 à 158 ms d'un essai à l'autre) : écart dans le bruit. La 0.4.1 ne fait rien de plus au démarrage (le thème est lu dans les réglages, Windows suivi à chaque image par une simple comparaison).

Méthode : `MEMOIRE_TRACE=<fichier>` écrit le temps entre la création du processus et la 1re image présentée ; CPU = temps processeur du processus entre 5 s et 20 s après le lancement, sans interaction ; RAM = mémoire privée à 20 s. Mode test : `--test-hors-ecran` (fenêtre invisible), `MEMOIRE_DIR` (journal de test), réglages `MemoireTest`, `APPDATA` / `LOCALAPPDATA` redirigés. Journal de démo : `MEMOIRE_DEMO_DIR=<dossier> cargo test --release journal_de_demo -- --ignored` (fonds fournis avec Windows, textes fictifs). Captures : `MEMOIRE_CAPTURE=<png>` (mode test), `MEMOIRE_SCENE=detail|apparence|jour-1|q=<texte>`, `MEMOIRE_TAILLE=1600x1000` + `MEMOIRE_ZOOM=1.25` (taille et échelle de la fenêtre de test : cadrage exact des maquettes).

## 7. Intégrations
Bilan : `Memoire.exe --stats-semaine --json [--semaine AAAA-MM-JJ]` → `{"v":1,"debut","copies","captures","par_jour":[7]}`. `par_jour` compte les copies et les captures, sans les secrets.

## 8. Limites connues
- Pas encore vérifiés à l'écran (règle §0) : le glisser-déposer vers les autres apps, la multi-sélection à la souris, la zone de notification et les raccourcis.
- Pas de collections dans la v1, seulement des épingles. Pas de mise à jour automatique.
- Un texte de plus de 1 Mo est tronqué. La recherche porte sur les 2 000 premiers caractères de chaque entrée.
- Alt+V est enregistré globalement. Si l'app au premier plan s'en sert, il faut l'ajouter à `laisser_raccourci`.
- La détection de la navigation privée se fait sur le titre de la fenêtre.

## 9. Pistes QoL (à valider)
Collections, coller automatique (en option), capture vidéo/GIF, recapturer la même zone, et ouvrir une capture dans le lecteur.
