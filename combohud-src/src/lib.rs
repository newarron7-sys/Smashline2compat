#![feature(proc_macro_hygiene)]
#![feature(simd_ffi)]
#![allow(unused, non_snake_case, non_upper_case_globals, static_mut_refs, unused_unsafe, unused_must_use)]

//! Compteur de combo façon Guilty Gear (« 12 HIT » + bandeau « COMBO ») pour TOUS les persos.
//!
//! - Détection des coups : crochet sur la fonction du jeu qui annonce « l'attaquant X a touché
//!   le défenseur Y » (même technique que M&L Combo FX / Bayonetta Combo Points / HDR).
//!   Les projectiles comptent pour le perso qui les a tirés.
//! - Le combo continue tant que l'adversaire ne peut pas agir (étourdi, saisi, au sol, trébuche).
//! - Affichage : des effets « système » (sys_combohud_d0 … d9, sys_combohud_hit, sys_combohud_combo)
//!   ajoutés au fichier d'effets commun (effect/system/common/ef_common.eff), placés chaque image
//!   devant la caméra, du côté du joueur (joueur 1 à gauche, joueur 2 à droite…).
//! - Réglages sans recompiler : sd:/ultimate/combo_hud/config.txt (créé au premier lancement).

use core::arch::aarch64::float32x4_t;
use smash::app::lua_bind::*;
use smash::app::*;
use smash::lib::lua_const::*;
use smash::lua2cpp::*;
use smash::phx::{Hash40, Vector3f};
use smash::lib::L2CValue;
use smashline::*;
use smash_script::*;

extern "C" {
    /// Zone visible par la caméra : [gauche, droite, haut, bas]
    #[link_name = "\u{1}_ZN3app6camera16get_camera_rangeEv"]
    fn get_camera_range() -> float32x4_t;
    /// lib::Singleton<app::FighterManager>::instance_
    #[link_name = "_ZN3lib9SingletonIN3app14FighterManagerEE9instance_E"]
    static FIGHTER_MANAGER: *mut smash::app::FighterManager;
}

// ------------------------------------------------------------------ réglages

#[derive(Clone, Copy)]
struct Cfg {
    enabled: bool,
    x: f32,
    y: f32,
    size: f32,
    /// 0 = automatique (joueurs 1, 3, 5, 7 à gauche ; 2, 4, 6, 8 à droite), 1 = tous à gauche, 2 = tous à droite
    side: i32,
    z: f32,
    quad: f32,
    min_hits: u32,
    linger: i32,
    /// images de tolérance après la fin de l'étourdissement de l'adversaire
    grace: i32,
    grace_cpu: i32,
    spacing: f32,
    /// 1 = aussi pour les ordinateurs
    cpu: bool,
    /// 1 = écrit ultimate/combo_hud/log.txt
    debug: bool,
    /// 1 = affiche en permanence un faux compteur (gauche = effets A, droite = effets B)
    test: bool,
    /// largeur / hauteur du rectangle de base de l'effet (le texte M&L d'origine fait 1680×480)
    aspect: f32,
    /// COUNTER façon Strive quand quelqu'un réussit un parry (bouclier parfait)
    counter: bool,
    counter_x: f32,
    counter_y: f32,
    counter_size: f32,
    counter_sound: bool,
    counter_test: bool,
    /// durée d'affichage du COUNTER en images (60 = 1 s)
    counter_duree: i32,
    /// son de bouclier cassé quand le combo atteint ce nombre de coups (0 = jamais)
    break_hits: u32,
    /// son « DANGER » + 2 tremblements de caméra quand le combo atteint ce nombre de coups (0 = jamais)
    danger_hits: u32,
    /// son « DANGER » quand on spike (météore) quelqu'un
    danger_spike: bool,
    /// la caméra tremble au parry
    parry_quake: bool,
    /// portrait de Final Smash du joueur (chara_6) + son quand le combo atteint ce nombre de coups (0 = jamais)
    cutin_hits: u32,
    /// contre réussi (Ike, Marth, Little Mac…) : COUNTER + portrait de Final Smash
    contre: bool,
    /// le coup du contre touche : zoom de coup critique
    contre_zoom: bool,
    /// parry : l'adversaire qui a frappé le bouclier est paralysé ce nombre d'images (0 = non)
    parry_paralysie: i32,
    /// dégâts du coup de paralysie (vraie paralysie du jeu ; plus de dégâts = paralysie plus longue)
    parry_paralysie_degats: f32,
    parry_crumple: bool,
    parry_danger: bool,
    parry_renvoi: bool,
    parry_focus: bool,
    focus_size: f32,
    focus_y: f32,
    focus_duree: i32,
    focus_zoom: f32,
    focus_gel: i32,
    focus_sombre: f32,
    focus_traits: bool,
    /// parry : zoom de la caméra sur le perso (0 = non) et durée du zoom en images
    parry_zoom: f32,
    parry_zoom_duree: i32,
    /// texte DANGER (police du COUNTER) : hauteur et hauteur à l'écran
    danger_size: f32,
    danger_y: f32,
    /// « STUN! » + étoiles sur l'adversaire à ce nombre de coups (0 = jamais)
    stun_hits: u32,
    /// taille de « ADVANTAGE!! » et décalage sous le COUNTER
    adv_size: f32,
    adv_dy: f32,
    adv_duree: i32,
    /// 0 = coupe tous les effets « hype » (tremblements, DANGER, portrait)
    effets: bool,
    /// jauge de vie en mode Endurance (sous les stocks)
    vie: bool,
    /// décalage de la jauge (unités du HUD, 1920 de large) par rapport à sa place dans le layout
    vie_dx: f32,
    vie_dy: f32,
    /// longueur et épaisseur (unités du HUD) ; contour noir
    vie_w: f32,
    vie_h: f32,
    vie_bord: f32,
    vie_retard: i32,
    /// modèle de couleurs (1 = Dragon Ball FighterZ, 2 = Street Fighter, 3 = vert -> rouge, 4 = Guilty Gear Strive)
    vie_style: i32,
    /// couleurs choisies (RRGGBB) ; -1 = celles du modèle
    vie_couleur: i32,
    vie_couleur_degats: i32,
    vie_couleur_fond: i32,
    vie_couleur_contour: i32,
    /// 1 = léger dégradé (haut plus clair)
    vie_relief: bool,
    /// biseau du bout de la jauge (0 = droit ; 1 = 45°) ; -1 = celui du modèle
    vie_pente: f32,
    /// 1 = le nom du perso dans la jauge (façon Strive) ; -1 = selon le modèle
    vie_nom: i32,
    /// « VS » entre les deux jauges (Endurance à 2 joueurs) : décalage et taille
    vs: bool,
    hud_layout: bool,
    vie_clignote: bool,
    vs_dx: f32,
    vs_dy: f32,
    vs_taille: f32,
    /// Endurance : à chaque stock (pas seulement la dernière), le perso à 0 PV est éjecté au ralenti, reste, puis disparaît
    ko: bool,
    ko_duree: i32,
    ko_ralenti: i32,
    ko_ralenti_force: i32,
}

const DEFAULT: Cfg = Cfg { enabled: true, x: 0.04, y: 0.40, size: 0.13, side: 0, z: 1.0, quad: 6.5, min_hits: 2, linger: 60, grace: 20, grace_cpu: -1, spacing: 1.0, cpu: true, debug: false, test: false, aspect: 3.5, counter: true, counter_x: 0.10, counter_y: 0.275, counter_size: 0.11, counter_sound: true, counter_test: false, counter_duree: 92, break_hits: 15, danger_hits: 30, danger_spike: true, parry_quake: true, cutin_hits: 25, effets: true, contre: true, contre_zoom: true, parry_paralysie: 1, parry_paralysie_degats: 4.0, parry_crumple: true, parry_danger: true, parry_renvoi: true, parry_focus: true, focus_size: 0.07, focus_y: 0.275, focus_duree: 60, focus_zoom: 1.5, focus_gel: 20, focus_sombre: 0.5, focus_traits: true, parry_zoom: 1.3, parry_zoom_duree: 14, danger_size: 0.13, danger_y: 0.47, stun_hits: 15, adv_size: 0.05, adv_dy: 0.085, adv_duree: 0, vie: true, vie_dx: 0.0, vie_dy: 0.0, vie_w: -1.0, vie_h: -1.0, vie_bord: -1.0, vie_retard: 40, vie_style: 6, vie_couleur: -1, vie_couleur_degats: -1, vie_couleur_fond: -1, vie_couleur_contour: -1, vie_relief: true, vie_pente: -1.0, vie_nom: -1, vs: true, hud_layout: true, vie_clignote: true, vs_dx: 0.0, vs_dy: 0.0, vs_taille: 1.0, ko: true, ko_duree: 180, ko_ralenti: 60, ko_ralenti_force: 2 };
static mut CFG: Cfg = DEFAULT;
static mut CFG_RELOADED: bool = false;
static mut ONLY: Vec<String> = Vec::new();
/// son joué au parry et au palier de coups (nom du son dans la banque se_common)
static mut SE_NAME: String = String::new();
/// durée maximale du son (en images) avant de le couper
static mut SE_LEN: i32 = 150;
/// son « DANGER » (celui du final zoom dans ton mod de sons)
static mut SE_DANGER: String = String::new();
/// son du portrait de Final Smash
static mut SE_CUTIN: String = String::new();
static mut SE_FOCUS: String = String::new();
/// paliers DANGER (ex. 30, 50, 65, 75)
static mut DANGER_LIST: Vec<u32> = Vec::new();
/// effets de combo au-dessus de la tête (style Mario & Luigi / Sonic Colors) : un nom par palier
static mut COMBO_FX: Vec<String> = Vec::new();
static mut COMBO_FX_HITS: Vec<u32> = Vec::new();
static mut ADV_LIST: Vec<u32> = Vec::new();
static mut BREAK_LIST: Vec<u32> = Vec::new();

const DIR: &str = "sd:/ultimate/combo_hud";
const CFG_PATH: &str = "sd:/ultimate/combo_hud/config.txt";
const CFG_TEXT: &str = "# Compteur de combo façon Guilty Gear, pour tous les persos. Modifie puis relance un match.\n\
# x / y : position (0 = bord gauche / haut de l'écran, 1 = bord droit / bas) — pas trop haut, l'UHD est en haut\n\
# size : hauteur des chiffres (part de la hauteur de l'écran)\n\
# side : 0 = auto (joueur 1 à gauche, joueur 2 à droite…), 1 = tous à gauche, 2 = tous à droite\n\
# z : décalage vers la caméra (garde 1 : plus grand, le compteur glisse vers les bords et bouge avec le zoom) · quad : si tout est trop GROS, augmente quad (ex. 9) ; trop PETIT, baisse-le (ex. 5)\n\
# aspect : si les chiffres sont trop LARGES, augmente aspect (ex. 4) ; trop ÉTROITS, baisse-le (ex. 3)\n\
# min_hits : coups minimum pour l'afficher · linger : images d'affichage après le combo\n\
# grace : délai (en images, 60 = 1 s) accordé après que l'adversaire peut de nouveau bouger pour placer le coup suivant\n\
# grace_cpu : le même délai mais pour les combos des ordinateurs (vide ou -1 = comme grace)\n\
# spacing : écart entre les chiffres (1 = normal, 1.2 pour la police Strive)\n\
# cpu : 1 = aussi pour les ordinateurs, 0 = seulement les joueurs humains\n\
# persos : vide = tous ; sinon la liste des persos concernés, ex. : persos = ike, mario, ken\n\
# test : 1 = faux compteur « 12 » permanent à gauche (pour régler la place et la taille) · debug : 1 = écrit log.txt\n\
enabled = 1\nx = 0.04\ny = 0.40\nsize = 0.13\nside = 0\nz = 1\nquad = 6.5\naspect = 3.5\nmin_hits = 2\nlinger = 60\ngrace = 20\ngrace_cpu = 30\nspacing = 1\ncpu = 1\npersos =\ntest = 0\ndebug = 0\n\
# --- COUNTER (parry / bouclier parfait) ---\n\
# counter : 1 = activé · counter_x / counter_y : centre du COUNTER du joueur 1 (le joueur 2 est en miroir à droite)\n\
# counter_size : hauteur (part de l'écran) · counter_sound : 1 = son (voir « son ») au parry · counter_test : 1 = un COUNTER toutes les 2,5 s pour régler la place\n\
counter = 1\ncounter_x = 0.10\ncounter_y = 0.275\ncounter_size = 0.11\ncounter_sound = 1\ncounter_test = 0\n\
# counter_duree : durée d'affichage du COUNTER en images (60 = 1 s ; 92 = durée de Strive)\n\
counter_duree = 92\n\
# break_hits : le son est joué quand un combo atteint ces nombres de coups (liste possible, ex. 15, 25, 40 ; 0 = jamais)\n\
# son : son joué au parry et à break_hits (se_common_dizzy = étourdi après un bouclier cassé) · son_duree : coupé après ce nombre d'images (60 = 1 s ; 180 = 3 s maximum ; 0 = 2,5 s)\n\
break_hits = 15\nson = se_common_dizzy\nson_duree = 150\n\
# --- DANGER ---\n\
# son_danger : son joué quand on spike quelqu'un et à danger_hits coups (celui du final zoom de ton mod de sons)\n\
# danger_hits : paliers où DANGER traverse l'écran + son DANGER + la caméra tremble 2 fois (vide = jamais) · danger_spike : 1 = son DANGER quand on spike\n\
# danger_size : hauteur du texte DANGER · danger_y : hauteur à l'écran (0 = haut, 1 = bas)\n\
# parry_quake : 1 = la caméra tremble au parry\n\
# combo_fx : effets au-dessus de la tête à chaque palier du combo (vide = aucun) · combo_fx_coups : nombre de coups de chaque palier (le dernier se répète à chaque coup ensuite)\n\
combo_fx = sys_combo_sonic_colors_good, sys_combo_sonic_colors_great, sys_combo_sonic_colors_awesome, sys_combo_sonic_colors_outstanding, sys_combo_sonic_colors_amazing\ncombo_fx_coups = 2, 3, 4, 5, 6\n\
son_danger = se_common_finishhit\ndanger_hits = 30, 50, 65, 75\ndanger_size = 0.13\ndanger_y = 0.47\ndanger_spike = 1\nparry_quake = 1\n\
# cutin_hits : à ce nombre de coups, le portrait de Final Smash du joueur (chara_6) apparaît avec son_cutin (0 = jamais)\n\
# effets : 0 = version « sans effets » (pas de tremblement, pas de DANGER, pas de portrait)\n\
cutin_hits = 25\nson_cutin = se_common_final_cutin\neffets = 1\n\
# contre : 1 = quand un contre se déclenche (Ike, Marth, Lucina, Roy, Chrom, Little Mac, Amphinobi, Shulk, Corrin, Peach, Daisy,\n\
#   Lucario, Incineroar, Sephiroth, K. Rool, Palutena) : COUNTER + portrait de Final Smash · contre_zoom : 1 = zoom de coup critique quand le contre touche\n\
contre = 1\ncontre_zoom = 1\n\
# parry_paralysie : 1 = au parry, l'adversaire qui a frappé ton bouclier reçoit une vraie paralysie (0 = non)\n\
# parry_paralysie_degats : dégâts du coup de paralysie (plus de dégâts = paralysie plus longue, ex. 3 à 8)\n\
parry_paralysie = 1\nparry_paralysie_degats = 4\n\
# parry_crumple : 1 = au parry, l'adversaire s'effondre (crumple), même loin (remplace la paralysie) · parry_danger : 1 = animation DANGER au parry\n\
parry_crumple = 1\nparry_danger = 1\n\
# parry_renvoi : 1 = le parry renvoie les projectiles à leur lanceur\n\
parry_renvoi = 1\n\
# parry_focus : 1 = à l'effondrement, arrêt sur image + écran assombri + zoom sur l'adversaire + FOCUS (violet) de son côté\n\
# son_focus · focus_size · focus_y · focus_duree · focus_zoom · focus_gel (arrêt sur image) · focus_sombre (0 à 1) · focus_traits\n\
parry_focus = 1\nson_focus = se_common_criticalhit\nfocus_size = 0.07\nfocus_y = 0.275\nfocus_duree = 60\nfocus_zoom = 1.5\nfocus_gel = 20\nfocus_sombre = 0.5\nfocus_traits = 1\n\
# parry_zoom : zoom de la caméra sur le perso au parry (0 = non, 1.3 = léger, 2 = fort) · parry_zoom_duree : durée en images\n\
parry_zoom = 1.3\nparry_zoom_duree = 14\n\
# advantage_hits : à ces nombres de coups (liste possible, ex. 15, 25), « ADVANTAGE!! » (italique, violet) sous le COUNTER (0 = jamais) · adv_size : taille · adv_dy : écart sous le COUNTER\n\
advantage_hits = 15\nadv_size = 0.05\nadv_dy = 0.085\n# adv_duree : temps d'affichage d'ADVANTAGE!! en images (60 = 1 s ; 0 = comme le COUNTER)\nadv_duree = 0\n\
# --- JAUGE DE VIE (mode Endurance seulement) ---\n\
# La jauge est dans le layout du HUD (fixe à l'écran) ; tout son aspect se règle ici, sans retoucher le layout.\n\
# vie : 1 = activée · vie_style : 1 = Dragon Ball FighterZ, 2 = Street Fighter, 3 = vert -> rouge, 4 = Guilty Gear Strive (biseau), 5 = Jimmles HUD (textures du mod Jimmles), 6 = jauge de boss (fine, violette, penchée, couleur unie), 7 = My Hero One's Justice (jaune, cadre noir, penchée), 8 = jauge de boss or / orange (comme le VS)\n\
# vie_style 6 : vie_dx positif = vers le centre de l'écran pour les deux joueurs\n\
# vie_pente : biseau du bout (0 = droit, 1 = 45°) · vie_nom : 1 = nom du perso dans la jauge, 0 ou vide = nom et plaque à leur place\n\
# vie_couleur / vie_couleur_degats / vie_couleur_fond / vie_couleur_contour : couleur en RRGGBB (ex. FFD214) ; vide = celle du modèle\n\
# vie_w : longueur · vie_h : épaisseur · vie_bord : contour · vie_dx / vie_dy : décalage (unités du HUD : l'écran fait 1920 x 1080 ; vie_dy positif = plus haut)\n\
# vie_relief : 1 = léger dégradé · vie_retard : images avant que la partie « dégâts » se vide\n\
# vie_clignote : 1 = jauge de boss (style 6 / 8) qui clignote en blanc quand on prend un coup, 0 = non\n\
vie = 1\nvie_style = 6\nvie_clignote = 1\nvie_pente =\nvie_nom =\nvie_couleur =\nvie_couleur_degats =\nvie_couleur_fond =\nvie_couleur_contour =\nvie_w =\nvie_h =\nvie_bord =\nvie_dx = 0\nvie_dy = 0\nvie_relief = 1\nvie_retard = 40\n\
# vs : 1 = « VS » entre les deux jauges (à 2 joueurs) · vs_dx / vs_dy : décalage (unités du HUD, vs_dy positif = plus haut) · vs_taille : 1 = normal\n\
vs = 1\nvs_dx = 0\nvs_dy = 0\nvs_taille = 1\n\
# hud_layout : 1 = compteur, COUNTER, DANGER, ADVANTAGE et FOCUS dessinés dans le layout du HUD (fixes à l'écran) ; 0 = en effets (ancienne méthode)\n\
hud_layout = 1\n\
# --- KO EN ENDURANCE (toutes les stocks) ---\n\
# ko : 1 = à 0 PV, même s'il reste des stocks, le perso est éjecté au ralenti, reste sur le terrain puis disparaît\n\
# ko_duree : images entre le KO et la disparition (60 = 1 s) · ko_ralenti : durée du ralenti (0 = pas de ralenti) · ko_ralenti_force : 2 = 2 fois plus lent\n\
ko = 1\nko_duree = 180\nko_ralenti = 60\nko_ralenti_force = 2\n";

unsafe fn load_cfg() {
    let mut c = DEFAULT;
    SE_NAME = String::from("se_common_dizzy");
    SE_DANGER = String::from("se_common_finishhit");
    SE_CUTIN = String::from("se_common_final_cutin");
    SE_FOCUS = String::from("se_common_criticalhit");
    DANGER_LIST = vec![30, 50, 65, 75];
    COMBO_FX = ["good", "great", "awesome", "outstanding", "amazing"].iter().map(|n| format!("sys_combo_sonic_colors_{}", n)).collect();
    COMBO_FX_HITS = vec![2, 3, 4, 5, 6];
    ADV_LIST = vec![15];
    BREAK_LIST = vec![15];
    match std::fs::read_to_string(CFG_PATH) {
        Ok(txt) => {
            for line in txt.lines() {
                let line = line.split('#').next().unwrap_or("");
                let mut it = line.splitn(2, '=');
                let (Some(k), Some(v)) = (it.next(), it.next()) else { continue };
                let (k, v) = (k.trim(), v.trim());
                if k == "son" {
                    SE_NAME = v.to_string();
                    continue;
                }
                if k.starts_with("vie_couleur") {
                    let hex = v.trim_start_matches('#');
                    let val = if hex.is_empty() { -1 } else { i32::from_str_radix(hex, 16).unwrap_or(-1) };
                    match k {
                        "vie_couleur" => c.vie_couleur = val,
                        "vie_couleur_degats" => c.vie_couleur_degats = val,
                        "vie_couleur_fond" => c.vie_couleur_fond = val,
                        "vie_couleur_contour" => c.vie_couleur_contour = val,
                        _ => {}
                    }
                    continue;
                }
                if k == "combo_fx" {
                    COMBO_FX = v.split(|ch: char| ch == ',' || ch.is_whitespace()).map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).collect();
                    continue;
                }
                if k == "combo_fx_coups" {
                    COMBO_FX_HITS = v.split(|ch: char| ch == ',' || ch.is_whitespace()).filter_map(|x| x.trim().parse::<f32>().ok()).filter(|x| *x > 0.0).map(|x| x as u32).collect();
                    continue;
                }
                if k == "danger_hits" {
                    DANGER_LIST = v.split(|ch: char| ch == ',' || ch.is_whitespace()).filter_map(|x| x.trim().parse::<f32>().ok()).filter(|x| *x > 0.0).map(|x| x as u32).collect();
                    continue;
                }
                if k == "break_hits" {
                    BREAK_LIST = v.split(|ch: char| ch == ',' || ch.is_whitespace()).filter_map(|x| x.trim().parse::<f32>().ok()).filter(|x| *x > 0.0).map(|x| x as u32).collect();
                    continue;
                }
                if k == "advantage_hits" || k == "stun_hits" {
                    ADV_LIST = v.split(|ch: char| ch == ',' || ch.is_whitespace()).filter_map(|x| x.trim().parse::<f32>().ok()).filter(|x| *x > 0.0).map(|x| x as u32).collect();
                    continue;
                }
                if k == "son_focus" {
                    SE_FOCUS = v.to_string();
                    continue;
                }
                if k == "son_cutin" {
                    SE_CUTIN = v.to_string();
                    continue;
                }
                if k == "son_danger" {
                    SE_DANGER = v.to_string();
                    continue;
                }
                if k == "son_duree" {
                    // jamais plus de 3 s (le son d'étourdissement est une boucle : sans arrêt il ne s'arrête jamais) ; 0 ou vide = 2,5 s
                    if let Ok(n) = v.parse::<i32>() { SE_LEN = if n <= 0 { 150 } else { n.min(180) }; }
                    continue;
                }
                if k == "persos" {
                    ONLY = v.split(|ch: char| ch == ',' || ch.is_whitespace()).filter(|s| !s.is_empty()).map(|s| s.to_lowercase()).collect();
                    continue;
                }
                let Ok(f) = v.parse::<f32>() else { continue };
                match k {
                    "enabled" => c.enabled = f != 0.0,
                    "x" => c.x = f,
                    "y" => c.y = f,
                    "size" => c.size = f,
                    "side" => c.side = f as i32,
                    "z" => c.z = f,
                    "quad" if f > 0.0 => c.quad = f,
                    "min_hits" => c.min_hits = f.max(1.0) as u32,
                    "linger" => c.linger = f as i32,
                    "grace" => c.grace = (f as i32).max(0),
                    "grace_cpu" => c.grace_cpu = f as i32,
                    "spacing" if f > 0.0 => c.spacing = f,
                    "cpu" => c.cpu = f != 0.0,
                    "debug" => c.debug = f != 0.0,
                    "test" => c.test = f != 0.0,
                    "aspect" if f > 0.0 => c.aspect = f,
                    "counter" => c.counter = f != 0.0,
                    "counter_x" => c.counter_x = f,
                    "counter_y" => c.counter_y = f,
                    "counter_size" if f > 0.0 => c.counter_size = f,
                    "counter_sound" => c.counter_sound = f != 0.0,
                    "counter_test" => c.counter_test = f != 0.0,
                    "counter_duree" => c.counter_duree = (f as i32).max(20),
                    "break_hits" => c.break_hits = f.max(0.0) as u32,
                    "danger_hits" => c.danger_hits = f.max(0.0) as u32,
                    "danger_spike" => c.danger_spike = f != 0.0,
                    "parry_quake" => c.parry_quake = f != 0.0,
                    "cutin_hits" => c.cutin_hits = f.max(0.0) as u32,
                    "contre" => c.contre = f != 0.0,
                    "contre_zoom" => c.contre_zoom = f != 0.0,
                    "parry_paralysie" => c.parry_paralysie = (f as i32).max(0),
                    "parry_paralysie_degats" => c.parry_paralysie_degats = f.max(0.0),
                    "parry_crumple" => c.parry_crumple = f != 0.0,
                    "parry_danger" => c.parry_danger = f != 0.0,
                    "parry_renvoi" => c.parry_renvoi = f != 0.0,
                    "parry_focus" => c.parry_focus = f != 0.0,
                    "focus_size" if f > 0.0 => c.focus_size = f,
                    "focus_y" => c.focus_y = f,
                    "focus_duree" => c.focus_duree = (f as i32).max(10),
                    "focus_zoom" => c.focus_zoom = f.max(0.0),
                    "focus_gel" => c.focus_gel = (f as i32).max(0),
                    "focus_sombre" => c.focus_sombre = f.clamp(0.0, 1.0),
                    "focus_traits" => c.focus_traits = f != 0.0,
                    "parry_zoom" => c.parry_zoom = f.max(0.0),
                    "parry_zoom_duree" => c.parry_zoom_duree = (f as i32).max(1),
                    "danger_size" if f > 0.0 => c.danger_size = f,
                    "danger_y" => c.danger_y = f,
                    "stun_hits" | "advantage_hits" => c.stun_hits = f.max(0.0) as u32,
                    "adv_size" if f > 0.0 => c.adv_size = f,
                    "adv_dy" => c.adv_dy = f,
                    "adv_duree" => c.adv_duree = (f as i32).max(0),
                    "effets" => c.effets = f != 0.0,
                    "vie" => c.vie = f != 0.0,
                    "vie_dx" => c.vie_dx = f,
                    "vie_dy" => c.vie_dy = f,
                    "vie_w" if f >= 10.0 => c.vie_w = f,
                    "vie_h" if f >= 1.0 => c.vie_h = f,
                    "vie_bord" if f >= 0.0 => c.vie_bord = f,
                    "vie_pente" if f >= 0.0 => c.vie_pente = f.min(3.0),
                    "vie_nom" => c.vie_nom = if f != 0.0 { 1 } else { 0 },
                    "vs" => c.vs = f != 0.0,
                    "hud_layout" => c.hud_layout = f != 0.0,
                    "vie_clignote" => c.vie_clignote = f != 0.0,
                    "vs_dx" => c.vs_dx = f,
                    "vs_dy" => c.vs_dy = f,
                    "vs_taille" => c.vs_taille = f.max(0.1),
                    "vie_style" => c.vie_style = (f as i32).clamp(1, 8),
                    "vie_relief" => c.vie_relief = f != 0.0,
                    "vie_retard" => c.vie_retard = (f as i32).max(0),
                    "ko" => c.ko = f != 0.0,
                    "ko_duree" => c.ko_duree = (f as i32).max(1),
                    "ko_ralenti" => c.ko_ralenti = (f as i32).max(0),
                    "ko_ralenti_force" => c.ko_ralenti_force = (f as i32).clamp(1, 8),
                    _ => {}
                }
            }
        }
        Err(_) => {
            let _ = std::fs::create_dir_all(DIR);
            let _ = std::fs::write(CFG_PATH, CFG_TEXT);
        }
    }
    if !c.effets {
        c.parry_quake = false;
        c.danger_spike = false;
        c.danger_hits = 0;
        DANGER_LIST.clear();
        ADV_LIST.clear();
        c.stun_hits = 0;
        c.cutin_hits = 0;
        c.contre_zoom = false;
        c.parry_zoom = 0.0;
    }
    CFG = c;
    log(&format!("config : enabled={} x={} y={} size={} side={} z={} quad={} min_hits={} cpu={} test={} aspect={} persos={:?}",
        c.enabled, c.x, c.y, c.size, c.side, c.z, c.quad, c.min_hits, c.cpu, c.test, c.aspect, ONLY));
}

// ------------------------------------------------------------------ journal (log.txt)

const LOG_PATH: &str = "sd:/ultimate/combo_hud/log.txt";
static mut LOG_LINES: u32 = 0;
static mut LOG_STARTED: bool = false;

/// journal de la jauge de vie : toujours écrit (même sans debug), quelques lignes seulement
static mut VIE_LOGS: u32 = 0;
unsafe fn log_vie(msg: &str) {
    if VIE_LOGS >= 30 {
        return;
    }
    VIE_LOGS += 1;
    let d = CFG.debug;
    CFG.debug = true;
    log(msg);
    CFG.debug = d;
}

unsafe fn log(msg: &str) {
    if !CFG.debug || LOG_LINES >= 600 {
        return;
    }
    use std::io::Write;
    let _ = std::fs::create_dir_all(DIR);
    let f = if LOG_STARTED {
        std::fs::OpenOptions::new().append(true).create(true).open(LOG_PATH)
    } else {
        LOG_STARTED = true;
        std::fs::File::create(LOG_PATH)
    };
    if let Ok(mut f) = f {
        let _ = writeln!(f, "{}", msg);
    }
    LOG_LINES += 1;
}

static mut SPAWN_LOGS: u32 = 0;
static mut SPAWN_SEEN: Vec<(String, u32)> = Vec::new();

static mut SEEN: [bool; 8] = [false; 8];
static mut TEST_A: Combo = INIT;
static mut TEST_T: u32 = 0;

/// Noms internes des persos (ceux du fichier combo_fx.toml de M&L Combo FX)
fn kind_name(kind: i32) -> &'static str {
    const N: &[(&str, i32)] = &[
        ("mario", 0x0), ("donkey", 0x1), ("link", 0x2), ("samus", 0x3), ("samusd", 0x4), ("yoshi", 0x5), ("kirby", 0x6), ("fox", 0x7),
        ("pikachu", 0x8), ("luigi", 0x9), ("ness", 0xa), ("captain", 0xb), ("purin", 0xc), ("peach", 0xd), ("daisy", 0xe), ("koopa", 0xf),
        ("ice_climber", 0x10), ("sheik", 0x11), ("zelda", 0x12), ("mariod", 0x13), ("pichu", 0x14), ("falco", 0x15), ("marth", 0x16), ("lucina", 0x17),
        ("younglink", 0x18), ("ganon", 0x19), ("mewtwo", 0x1a), ("roy", 0x1b), ("chrom", 0x1c), ("gamewatch", 0x1d), ("metaknight", 0x1e), ("pit", 0x1f),
        ("pitb", 0x20), ("szerosuit", 0x21), ("wario", 0x22), ("snake", 0x23), ("ike", 0x24), ("pzenigame", 0x25), ("pfushigisou", 0x26), ("plizardon", 0x27),
        ("diddy", 0x28), ("lucas", 0x29), ("sonic", 0x2a), ("dedede", 0x2b), ("pikmin", 0x2c), ("lucario", 0x2d), ("robot", 0x2e), ("toonlink", 0x2f),
        ("wolf", 0x30), ("murabito", 0x31), ("rockman", 0x32), ("wiifit", 0x33), ("rosetta", 0x34), ("littlemac", 0x35), ("gekkouga", 0x36), ("miifighter", 0x37),
        ("miiswordsman", 0x38), ("miigunner", 0x39), ("palutena", 0x3a), ("pacman", 0x3b), ("reflet", 0x3c), ("shulk", 0x3d), ("koopajr", 0x3e), ("duckhunt", 0x3f),
        ("ryu", 0x40), ("ken", 0x41), ("cloud", 0x42), ("kamui", 0x43), ("bayonetta", 0x44), ("inkling", 0x45), ("ridley", 0x46), ("simon", 0x47),
        ("richter", 0x48), ("krool", 0x49), ("shizue", 0x4a), ("gaogaen", 0x4b), ("packun", 0x51), ("jack", 0x52), ("brave", 0x53), ("buddy", 0x54),
        ("dolly", 0x55), ("master", 0x56), ("tantan", 0x57), ("pickel", 0x58), ("edge", 0x59), ("eflame", 0x5a), ("elight", 0x5b), ("demon", 0x5c),
        ("trail", 0x5d),
    ];
    N.iter().find(|(_, k)| *k == kind).map(|(n, _)| *n).unwrap_or("")
}

unsafe fn allowed(boma: *mut BattleObjectModuleAccessor) -> bool {
    if !CFG.enabled {
        return false;
    }
    if !ONLY.is_empty() {
        let n = kind_name(utility::get_kind(&mut *boma));
        if !ONLY.iter().any(|o| o == n) {
            return false;
        }
    }
    true
}

// ------------------------------------------------------------------ état (un par joueur)

const NONE: u32 = 0;
const FADE: i32 = 12;
const POP: i32 = 6;

#[derive(Clone, Copy)]
struct Combo {
    hits: u32,
    active: bool,
    linger: i32,
    pop: i32,
    since: i32,
    free: i32,
    snd: bool,
    danger: bool,
    quake_t: i32,
    cutin: bool,
    fx: u32,
    tick: u32,
    last_hit_tick: u32,
    digits: [(i32, u32); 3],
    hit: u32,
    combo: u32,
}
const INIT: Combo = Combo { hits: 0, active: false, linger: 0, pop: 0, since: 0, free: 0, snd: false, danger: false, quake_t: -1, cutin: false, fx: 0, tick: 0, last_hit_tick: u32::MAX, digits: [(-1, NONE); 3], hit: NONE, combo: NONE };
static mut ST: [Combo; 8] = [INIT; 8];

unsafe fn entry(boma: *mut BattleObjectModuleAccessor) -> usize {
    WorkModule::get_int(boma, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID).clamp(0, 7) as usize
}

unsafe fn add_hit(owner: *mut BattleObjectModuleAccessor) {
    let s = &mut ST[entry(owner)];
    if s.last_hit_tick == s.tick {
        return; // plusieurs hitbox du même coup sur la même image : un seul coup
    }
    s.last_hit_tick = s.tick;
    if !s.active {
        s.hits = 0;
    }
    s.hits = (s.hits + 1).min(999);
    if BREAK_LIST.contains(&s.hits) {
        s.snd = true;
    }
    if ADV_LIST.contains(&s.hits) {
        SFX[entry(owner)].start = true;
    }
    if CFG.cutin_hits > 0 && s.hits == CFG.cutin_hits {
        s.cutin = true;
    }
    // palier d'effet de combo : nombre de paliers atteints (le dernier se répète à chaque coup)
    let tier = COMBO_FX_HITS.iter().take(COMBO_FX.len()).filter(|t| **t <= s.hits).count() as u32;
    if tier > 0 {
        s.fx = tier;
    }
    if DANGER_LIST.contains(&s.hits) {
        s.danger = true;
        s.quake_t = 0;
        DFX[entry(owner)].start = true;
    }
    s.active = true;
    s.linger = 0;
    s.pop = POP;
    s.since = 0;
    s.free = 0;
}

// ------------------------------------------------------------------ détection des coups (crochet)

static mut COLLISION_HIT_OFFSET: usize = 0x67a7b0;

#[skyline::hook(offset = COLLISION_HIT_OFFSET)]
unsafe fn notify_log_event_collision_hit(fighter_manager: u64, attacker_id: u32, defender_id: u32, damage: f32, attack_kind: i32, meteor: bool) -> u64 {
    let ret = original!()(fighter_manager, attacker_id, defender_id, damage, attack_kind, meteor);
    if !sv_battle_object::is_active(attacker_id) || !sv_battle_object::is_active(defender_id) {
        return ret;
    }
    let attacker = sv_battle_object::module_accessor(attacker_id);
    let defender = sv_battle_object::module_accessor(defender_id);
    if attacker.is_null() || defender.is_null() {
        return ret;
    }
    let acat = utility::get_category(&mut *attacker);
    let dcat = utility::get_category(&mut *defender);
    if dcat != *BATTLE_OBJECT_CATEGORY_FIGHTER {
        return ret;
    }
    let owner = if acat == *BATTLE_OBJECT_CATEGORY_FIGHTER {
        attacker
    } else if acat == *BATTLE_OBJECT_CATEGORY_WEAPON {
        let oid = WorkModule::get_int(attacker, *WEAPON_INSTANCE_WORK_ID_INT_LINK_OWNER) as u32;
        if !sv_battle_object::is_active(oid) {
            return ret;
        }
        sv_battle_object::module_accessor(oid)
    } else {
        return ret;
    };
    if owner.is_null() || utility::get_category(&mut *owner) != *BATTLE_OBJECT_CATEGORY_FIGHTER || owner == defender {
        return ret;
    }
    if damage <= 0.0 {
        return ret;
    }
    credit(owner, defender, damage);
    // le coup d'un contre touche → zoom de coup critique (demandé pour la prochaine image du perso)
    let oe = entry(owner);
    if CFG.contre && CFG.contre_zoom && !CRIT_DONE[oe] && in_contre(owner) {
        CRIT_DONE[oe] = true;
        CRIT_REQ[oe] = defender_id;
    }
    ret
}

/// dernier attaquant de chaque joueur (pour savoir qui a fait le spike)
static mut LAST_ATTACKER: [i32; 8] = [-1; 8];
static mut METEOR_PREV: [bool; 8] = [false; 8];
static mut LAST_VICTIM: [i32; 8] = [-1; 8];

/// crédite un coup au propriétaire (le défenseur perd son propre combo)
unsafe fn credit(owner: *mut BattleObjectModuleAccessor, defender: *mut BattleObjectModuleAccessor, damage: f32) {
    LAST_ATTACKER[entry(defender)] = entry(owner) as i32;
    LAST_VICTIM[entry(owner)] = entry(defender) as i32;
    let d = &mut ST[entry(defender)];
    if d.active {
        d.active = false;
        d.linger = CFG.linger + FADE;
    }
    add_hit(owner);
    let s = &ST[entry(owner)];
    log(&format!("coup : attaquant joueur {} ({}) -> joueur {} , dégâts {:.1}, combo = {}",
        entry(owner) + 1, kind_name(utility::get_kind(&mut *owner)), entry(defender) + 1, damage, s.hits));
}

/// propriétaire « combattant » d'un objet (projectile → son tireur)
unsafe fn fighter_owner(o: *mut BattleObjectModuleAccessor) -> *mut BattleObjectModuleAccessor {
    if o.is_null() {
        return core::ptr::null_mut();
    }
    let cat = utility::get_category(&mut *o);
    if cat == *BATTLE_OBJECT_CATEGORY_FIGHTER {
        return o;
    }
    if cat == *BATTLE_OBJECT_CATEGORY_WEAPON {
        let oid = WorkModule::get_int(o, *WEAPON_INSTANCE_WORK_ID_INT_LINK_OWNER) as u32;
        if sv_battle_object::is_active(oid) {
            let w = sv_battle_object::module_accessor(oid);
            if !w.is_null() && utility::get_category(&mut *w) == *BATTLE_OBJECT_CATEGORY_FIGHTER {
                return w;
            }
        }
    }
    core::ptr::null_mut()
}

/// coups « absolus » : projections (chopes) et nombreux coups de Final Smash
unsafe fn credit_absolute(attacker: *mut BattleObjectModuleAccessor, target_id: u32) {
    if !sv_battle_object::is_active(target_id) {
        return;
    }
    let defender = sv_battle_object::module_accessor(target_id);
    if defender.is_null() || utility::get_category(&mut *defender) != *BATTLE_OBJECT_CATEGORY_FIGHTER {
        return;
    }
    let owner = fighter_owner(attacker);
    if owner.is_null() || owner == defender {
        return;
    }
    credit(owner, defender, -1.0);
}

/// Renvoi des projectiles au parry : quand le jeu met le bouclier en « bouclier parfait »,
/// on le remplace par le « bouclier parfait réflecteur » du jeu (compétence d'esprit « Renvoi au bouclier parfait »).
#[skyline::hook(replace = ShieldModule::set_shield_type)]
unsafe fn set_shield_type_hook(boma: *mut BattleObjectModuleAccessor, ty: ShieldType, a3: i32, a4: i32) {
    if CFG.parry_renvoi && !boma.is_null() && utility::get_category(&mut *boma) == *BATTLE_OBJECT_CATEGORY_FIGHTER {
        if ty.0 == *SHIELD_TYPE_JUST_SHIELD {
            original!()(boma, ShieldType(*SHIELD_TYPE_JUST_SHIELD_REFLECTOR), a3, a4);
            ReflectorModule::set_status(boma, 0, ShieldStatus(*SHIELD_STATUS_NORMAL), *FIGHTER_REFLECTOR_GROUP_JUST_SHIELD);
            return;
        }
        ReflectorModule::set_status(boma, 0, ShieldStatus(*SHIELD_STATUS_NONE), *FIGHTER_REFLECTOR_GROUP_JUST_SHIELD);
    }
    original!()(boma, ty, a3, a4);
}

#[skyline::hook(replace = AttackModule::hit_absolute)]
unsafe fn hit_absolute_hook(boma: *mut BattleObjectModuleAccessor, id: i32, target: u32, pos: *const Vector3f, a5: i32, a6: i32) -> u64 {
    let ret = original!()(boma, id, target, pos, a5, a6);
    credit_absolute(boma, target);
    ret
}

#[skyline::hook(replace = AttackModule::hit_absolute_joint)]
unsafe fn hit_absolute_joint_hook(boma: *mut BattleObjectModuleAccessor, id: i32, target: u32, joint: Hash40, a5: i32, a6: i32) -> u64 {
    let ret = original!()(boma, id, target, joint, a5, a6);
    credit_absolute(boma, target);
    ret
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Début de la fonction « coup qui touche » (pour la retrouver même si l'adresse change)
static COLLISION_HIT_CODE: &[u8] = &[
    0xff, 0x03, 0x03, 0xd1, 0xe8, 0x2b, 0x00, 0xfd, 0xfc, 0x6f, 0x06, 0xa9, 0xfa, 0x67, 0x07, 0xa9,
    0xf8, 0x5f, 0x08, 0xa9, 0xf6, 0x57, 0x09, 0xa9, 0xf4, 0x4f, 0x0a, 0xa9, 0xfd, 0x7b, 0x0b, 0xa9,
    0xfd, 0xc3, 0x02, 0x91, 0xfb, 0x03, 0x00, 0xaa,
];

// ------------------------------------------------------------------ combo en cours ?

unsafe fn opponent_stunned(me: usize) -> bool {
    let stun = [
        *FIGHTER_STATUS_KIND_DAMAGE, *FIGHTER_STATUS_KIND_DAMAGE_AIR, *FIGHTER_STATUS_KIND_DAMAGE_FALL, *FIGHTER_STATUS_KIND_DAMAGE_FLY,
        *FIGHTER_STATUS_KIND_DAMAGE_FLY_ROLL, *FIGHTER_STATUS_KIND_DAMAGE_FLY_METEOR,
        *FIGHTER_STATUS_KIND_DAMAGE_FLY_REFLECT_LR, *FIGHTER_STATUS_KIND_DAMAGE_FLY_REFLECT_U, *FIGHTER_STATUS_KIND_DAMAGE_FLY_REFLECT_D,
        *FIGHTER_STATUS_KIND_DAMAGE_SLEEP, *FIGHTER_STATUS_KIND_DAMAGE_SLEEP_START, *FIGHTER_STATUS_KIND_DAMAGE_SLEEP_FALL,
        *FIGHTER_STATUS_KIND_DAMAGE_SONG, *FIGHTER_STATUS_KIND_DAMAGE_SONG_START, *FIGHTER_STATUS_KIND_DAMAGE_SONG_FALL,
        // saisies (chopes) et projections
        *FIGHTER_STATUS_KIND_CAPTURE_PULLED, *FIGHTER_STATUS_KIND_CAPTURE_WAIT, *FIGHTER_STATUS_KIND_CAPTURE_DAMAGE,
        *FIGHTER_STATUS_KIND_CAPTURE_CUT, *FIGHTER_STATUS_KIND_CAPTURE_JUMP, *FIGHTER_STATUS_KIND_THROWN,
        *FIGHTER_STATUS_KIND_CAPTURE_PULLED_YOSHI, *FIGHTER_STATUS_KIND_CAPTURE_WAIT_YOSHI, *FIGHTER_STATUS_KIND_CAPTURE_DAMAGE_YOSHI, *FIGHTER_STATUS_KIND_CAPTURE_YOSHI,
        *FIGHTER_STATUS_KIND_CAPTURE_PULLED_FISHINGROD, *FIGHTER_STATUS_KIND_CAPTURE_PULLED_PICKEL, *FIGHTER_STATUS_KIND_CAPTURE_JACK_WIRE,
        *FIGHTER_STATUS_KIND_CATCHED_GANON, *FIGHTER_STATUS_KIND_CATCHED_AIR_GANON, *FIGHTER_STATUS_KIND_CATCHED_AIR_FALL_GANON, *FIGHTER_STATUS_KIND_CATCHED_AIR_END_GANON, *FIGHTER_STATUS_KIND_CATCHED_CUT_GANON,
        *FIGHTER_STATUS_KIND_CATCHED_REFLET, *FIGHTER_STATUS_KIND_CATCHED_RIDLEY, *FIGHTER_STATUS_KIND_CATCHED_PICKEL_TROLLEY,
        *FIGHTER_STATUS_KIND_CLUNG_CAPTAIN, *FIGHTER_STATUS_KIND_CLUNG_GANON, *FIGHTER_STATUS_KIND_CLUNG_DIDDY, *FIGHTER_STATUS_KIND_CLUNG_DAMAGE_DIDDY, *FIGHTER_STATUS_KIND_CLUNG_THROWN_DIDDY,
        *FIGHTER_STATUS_KIND_SHOULDERED_DONKEY, *FIGHTER_STATUS_KIND_SHOULDERED_DONKEY_START, *FIGHTER_STATUS_KIND_SHOULDERED_DONKEY_THROWN,
        *FIGHTER_STATUS_KIND_SWALLOWED, *FIGHTER_STATUS_KIND_SWALLOWED_CAPTURE, *FIGHTER_STATUS_KIND_SWALLOWED_DRINK, *FIGHTER_STATUS_KIND_SWALLOWED_THROWN, *FIGHTER_STATUS_KIND_SWALLOWED_THROWN_STAR,
        *FIGHTER_STATUS_KIND_BITTEN_WARIO_START, *FIGHTER_STATUS_KIND_BITTEN_WARIO, *FIGHTER_STATUS_KIND_BITTEN_WARIO_END,
        *FIGHTER_STATUS_KIND_SWING_GAOGAEN_CATCHED, *FIGHTER_STATUS_KIND_SWING_GAOGAEN_SHOULDER, *FIGHTER_STATUS_KIND_SWING_GAOGAEN_LARIAT, *FIGHTER_STATUS_KIND_SWING_GAOGAEN_THROWN,
        *FIGHTER_STATUS_KIND_MIIFIGHTER_SUPLEX_CATCHED, *FIGHTER_STATUS_KIND_MIIFIGHTER_SUPLEX_THROWN, *FIGHTER_STATUS_KIND_MIIFIGHTER_SUPLEX_AIR_CAPTURED,
        *FIGHTER_STATUS_KIND_MEWTWO_THROWN, *FIGHTER_STATUS_KIND_THROW_KIRBY, *FIGHTER_STATUS_KIND_DOLLY_SUPER_SPECIAL2_CAPTURE,
        *FIGHTER_STATUS_KIND_YOSHI_EGG, *FIGHTER_STATUS_KIND_KOOPA_DIVED, *FIGHTER_STATUS_KIND_BIND, *FIGHTER_STATUS_KIND_STABBED_DAMAGE,
        // au sol, trébuche, enterré, étourdi, gelé, endormi
        *FIGHTER_STATUS_KIND_DOWN, *FIGHTER_STATUS_KIND_DOWN_DAMAGE, *FIGHTER_STATUS_KIND_DOWN_REFLECT_LR, *FIGHTER_STATUS_KIND_DOWN_WAIT, *FIGHTER_STATUS_KIND_DOWN_CONTINUE, *FIGHTER_STATUS_KIND_DOWN_WAIT_CONTINUE,
        *FIGHTER_STATUS_KIND_LAY_DOWN, *FIGHTER_STATUS_KIND_SLIP, *FIGHTER_STATUS_KIND_SLIP_DAMAGE,
        *FIGHTER_STATUS_KIND_BURY, *FIGHTER_STATUS_KIND_BURY_WAIT, *FIGHTER_STATUS_KIND_FURAFURA, *FIGHTER_STATUS_KIND_FURAFURA_STAND, *FIGHTER_STATUS_KIND_ICE,
        *FIGHTER_STATUS_KIND_SLEEP, *FIGHTER_STATUS_KIND_SLEEP_START, *FIGHTER_STATUS_KIND_SLEEP_FALL,
        *FIGHTER_STATUS_KIND_TREAD_DAMAGE, *FIGHTER_STATUS_KIND_TREAD_DAMAGE_AIR, *FIGHTER_STATUS_KIND_TREAD_DAMAGE_RV,
        *FIGHTER_STATUS_KIND_SHIELD_BREAK_FLY, *FIGHTER_STATUS_KIND_SHIELD_BREAK_FALL, *FIGHTER_STATUS_KIND_SHIELD_BREAK_DOWN,
        *FIGHTER_STATUS_KIND_SAVING_DAMAGE, *FIGHTER_STATUS_KIND_SAVING_DAMAGE_AIR, *FIGHTER_STATUS_KIND_SAVING_DAMAGE_FLY,
        // pris dans un Final Smash
        *FIGHTER_STATUS_KIND_KIRBY_FINAL_CAPTURE, *FIGHTER_STATUS_KIND_MURABITO_FINAL_CAPTURE, *FIGHTER_STATUS_KIND_PACKUN_FINAL_CAPTURE, *FIGHTER_STATUS_KIND_SHEIK_FINAL_CAPTURE,
        *FIGHTER_STATUS_KIND_LITTLEMAC_KO_CAPTURE, *FIGHTER_STATUS_KIND_CAPTAIN_FINAL_FURAFURA, *FIGHTER_STATUS_KIND_DUCKHUNT_FINAL_FURAFURA, *FIGHTER_STATUS_KIND_SHULK_FINAL_FURAFURA,
    ];
    for i in 0..8 {
        if i == me as i32 {
            continue;
        }
        let id = Fighter::get_id_from_entry_id(i);
        if id == 0 || id == 0x50000000 || !sv_battle_object::is_active(id) {
            continue;
        }
        let o = sv_battle_object::module_accessor(id);
        if o.is_null() {
            continue;
        }
        let st = StatusModule::status_kind(o);
        if StopModule::is_stop(o)
            || stun.contains(&st)
            || WorkModule::get_float(o, *FIGHTER_INSTANCE_WORK_ID_FLOAT_DAMAGE_REACTION_FRAME) > 0.0
        {
            return true;
        }
    }
    false
}

// ------------------------------------------------------------------ affichage

unsafe fn spawn(boma: *mut BattleObjectModuleAccessor, name: &str) -> u32 {
    let zero = Vector3f { x: 0.0, y: 0.0, z: 0.0 };
    let h = EffectModule::req(boma, Hash40::new(name), &zero, &zero, 1.0, 0, -1, false, 0) as u32;
    if h != 0 && EffectModule::is_exist_effect(boma, h) {
        EffectModule::set_disable_render_offset_last(boma);
        EffectModule::enable_sync_init_pos_last(boma);
        EffectModule::set_billboard(boma, h, true);
    }
    let seen = SPAWN_SEEN.iter_mut().find(|(n, _)| n == name);
    let cnt = match seen {
        Some(e) => { e.1 += 1; e.1 }
        None => { SPAWN_SEEN.push((name.to_string(), 1)); 1 }
    };
    if cnt <= 3 {
        log(&format!("effet {} -> handle {} existe={}", name, h, h != 0 && EffectModule::is_exist_effect(boma, h)));
    }
    h
}

unsafe fn kill(boma: *mut BattleObjectModuleAccessor, h: &mut u32) {
    if *h & SPR_FLAG != 0 {
        spr_free(*h);
        *h = NONE;
        return;
    }
    if *h != NONE {
        if EffectModule::is_exist_effect(boma, *h) {
            // cacher puis tuer immédiatement (comme Bayonetta Combo Points), sinon l'ancien chiffre reste dans le décor
            EffectModule::set_visible(boma, *h, false);
            EffectModule::kill(boma, *h, true, true);
        }
        *h = NONE;
    }
}

unsafe fn place(boma: *mut BattleObjectModuleAccessor, h: &mut u32, name: &str, cam: [f32; 4], c: &Cfg, cx: f32, cy: f32, w: f32, hgt: f32, alpha: f32) {
    if lay_on() {
        // HUD dans le layout : cam = écran virtuel 1920 x 1080 (voir hud_cam)
        if *h != NONE && *h & SPR_FLAG == 0 {
            kill(boma, h);
        }
        let [l, r, t, b] = cam;
        let tex = tex_of(name);
        // bandeaux (COUNTER, DANGER, ADVANTAGE, FOCUS, traînées, étincelles) : 0,8 = taille vue en jeu avec les effets
        let k = if tex >= 12 && tex != 255 { 0.8 } else { 1.0 };
        spr_set(h, entry(boma), tex, l + cx * (r - l) - 960.0, t - cy * (t - b) - 540.0, w * k, hgt * k, alpha);
        return;
    }
    if *h & SPR_FLAG != 0 {
        spr_free(*h);
        *h = NONE;
    }
    if *h == NONE || !EffectModule::is_exist_effect(boma, *h) {
        *h = spawn(boma, name);
        if *h == NONE {
            return;
        }
    }
    let [l, r, t, b] = cam;
    let pos = Vector3f { x: l + cx * (r - l), y: t - cy * (t - b), z: c.z };
    let sc = Vector3f { x: w / (c.quad * c.aspect), y: hgt / c.quad, z: 1.0 };
    EffectModule::set_pos(boma, *h, &pos);
    EffectModule::set_scale(boma, *h, &sc);
    EffectModule::set_alpha(boma, *h, alpha);
    EffectModule::set_visible(boma, *h, true);
}

// ------------------------------------------------------------------ HUD dans le layout (conteneur « chud » d'info_melee)
// Le compteur, COUNTER, DANGER, ADVANTAGE et FOCUS sont des images du layout du HUD : fixes à l'écran,
// elles ne bougent plus avec la caméra. Le jeu (fighter_frame) remplit SPR ; le dessin du HUD place les images.
// Un « handle » de sprite = SPR_FLAG | génération << 8 | index (les handles d'effets du jeu n'ont jamais ce bit).
const SPR_FLAG: u32 = 0x4000_0000;
const SPR_N: usize = 64;
#[derive(Clone, Copy)]
struct Spr {
    used: bool,
    gen: u32,
    owner: usize,
    tick: u32,
    tex: u8,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    rgb: (f32, f32, f32),
    a: f32,
}
const SPR0: Spr = Spr { used: false, gen: 0, owner: 0, tick: 0, tex: 255, x: 0.0, y: 0.0, w: 0.0, h: 0.0, rgb: (1.0, 1.0, 1.0), a: 0.0 };
static mut SPR: [Spr; SPR_N] = [SPR0; SPR_N];
static mut SPR_GEN: u32 = 0;
/// le layout installé contient le conteneur « chud » (vu au dernier dessin du HUD)
static mut CHUD_OK: bool = false;
static mut CHUD_LOG: bool = false;
/// images du conteneur, par texture (même ordre que dans le layout : traînées derrière, étincelles devant)
const CHUD_POOL: [(u8, u8); 18] = [(14, 4), (12, 3), (15, 2), (16, 3), (17, 3), (11, 3), (10, 3),
    (0, 4), (1, 4), (2, 4), (3, 4), (4, 4), (5, 4), (6, 4), (7, 4), (8, 4), (9, 4), (13, 12)];

unsafe fn lay_on() -> bool {
    CFG.hud_layout && CHUD_OK
}

/// caméra pour le HUD : en mode layout, un « écran » virtuel de 1920 x 1080 (unités du layout)
unsafe fn hud_cam() -> [f32; 4] {
    if lay_on() {
        [0.0, 1920.0, 1080.0, 0.0]
    } else {
        core::mem::transmute(get_camera_range())
    }
}

fn tex_of(name: &str) -> u8 {
    let n = name.strip_prefix("sys_combohud_").unwrap_or(name);
    match n {
        "hit" => 10,
        "combo" => 11,
        "counter" => 12,
        "spark" => 13,
        "swoosh" => 14,
        "danger" => 15,
        "adv" => 16,
        "focus" => 17,
        _ => match n.strip_prefix('d').and_then(|d| d.parse::<u8>().ok()) {
            Some(d) if d < 10 => d,
            _ => 255,
        },
    }
}

/// encore redessiné par son joueur (sinon : abandonné, on ne l'affiche plus et la place est réutilisable)
unsafe fn spr_alive(s: &Spr) -> bool {
    s.used && s.owner < 8 && ST[s.owner].tick.wrapping_sub(s.tick) <= 2
}

unsafe fn spr_index(h: u32) -> Option<usize> {
    if h & SPR_FLAG == 0 {
        return None;
    }
    let k = (h & 0xff) as usize;
    if k < SPR_N && SPR[k].used && SPR[k].gen == (h >> 8) & 0x3f_ffff { Some(k) } else { None }
}

unsafe fn spr_free(h: u32) {
    if let Some(k) = spr_index(h) {
        SPR[k].used = false;
    }
}

unsafe fn spr_set(h: &mut u32, owner: usize, tex: u8, x: f32, y: f32, w: f32, hh: f32, a: f32) {
    let i = match spr_index(*h) {
        Some(k) => k,
        None => {
            let Some(k) = (0..SPR_N).find(|&k| !spr_alive(&SPR[k])) else {
                *h = NONE;
                return;
            };
            SPR_GEN = SPR_GEN % 0x3f_ffff + 1;
            SPR[k] = Spr { used: true, gen: SPR_GEN, ..SPR0 };
            *h = SPR_FLAG | (SPR_GEN << 8) | k as u32;
            k
        }
    };
    let s = &mut SPR[i];
    s.owner = owner.min(7);
    s.tick = ST[s.owner].tick;
    s.tex = tex;
    s.x = x;
    s.y = y;
    s.w = w;
    s.h = hh;
    s.a = a;
}

/// teinte d'un élément du HUD (effet du jeu ou image du layout)
unsafe fn fx_rgb(boma: *mut BattleObjectModuleAccessor, h: u32, rgb: (f32, f32, f32)) {
    if h == NONE {
        return;
    }
    if h & SPR_FLAG != 0 {
        if let Some(k) = spr_index(h) {
            SPR[k].rgb = rgb;
        }
        return;
    }
    EffectModule::set_rgb(boma, h, rgb.0, rgb.1, rgb.2);
}

/// dessin du HUD (fil de rendu) : place les images du conteneur « chud » d'après SPR
unsafe fn chud_draw(root: &skyline::nn::ui2d::Pane) {
    use smash::ui2d::SmashPane;
    // recherche récursive (même fonction que pour la jauge de vie, éprouvée en jeu)
    let Some(cont) = root.find_pane_by_name_recursive("chud") else {
        if !CHUD_LOG {
            CHUD_LOG = true;
            log_vie("HUD de combo : conteneur chud ABSENT du layout -> compteur en effets (layout.arc pas remplacé ?)");
        }
        CHUD_OK = false;
        return;
    };
    if !CHUD_OK && !CHUD_LOG {
        CHUD_LOG = true;
        log_vie("HUD de combo : conteneur chud trouvé dans le layout (compteur fixe à l'écran)");
    }
    CHUD_OK = true;
    let on = CFG.hud_layout;
    for (tex, n) in CHUD_POOL {
        let mut j = 0u8;
        if on {
            for i in 0..SPR_N {
                if j >= n {
                    break;
                }
                let s = SPR[i];
                if s.tex != tex || !spr_alive(&s) || !(s.a > 0.003) || !(s.w > 0.1) || !(s.h > 0.1) {
                    continue;
                }
                if let Some(p) = cont.find_pane_by_name_recursive(&format!("ch{:02}_{}", tex, j)) {
                    pane_geom(p, s.x, s.y, 1.0, 1.0, s.w, s.h);
                    let c = |v: f32| (v * 255.0).clamp(0.0, 255.0) as u8;
                    let col = [c(s.rgb.0), c(s.rgb.1), c(s.rgb.2), c(s.a)];
                    pic_rgba(p, col, col, col, col);
                }
                j += 1;
            }
        }
        while j < n {
            if let Some(p) = cont.find_pane_by_name_recursive(&format!("ch{:02}_{}", tex, j)) {
                p.set_visible(false);
            }
            j += 1;
        }
    }
}

unsafe fn hide_all(boma: *mut BattleObjectModuleAccessor, s: &mut Combo) {
    for d in s.digits.iter_mut() {
        kill(boma, &mut d.1);
        d.0 = -1;
    }
    kill(boma, &mut s.hit);
    kill(boma, &mut s.combo);
}

const DIGIT_NAMES: [&str; 10] = [
    "sys_combohud_d0", "sys_combohud_d1", "sys_combohud_d2", "sys_combohud_d3", "sys_combohud_d4",
    "sys_combohud_d5", "sys_combohud_d6", "sys_combohud_d7", "sys_combohud_d8", "sys_combohud_d9",
];

unsafe fn draw(boma: *mut BattleObjectModuleAccessor, me: usize, s: &mut Combo, c: &Cfg, alpha: f32) {
    let left = match c.side {
        1 => true,
        2 => false,
        _ => me % 2 == 0,
    };
    let prefix = "sys_combohud_";
    draw_at(boma, s, c, alpha, prefix, left);
}

unsafe fn draw_at(boma: *mut BattleObjectModuleAccessor, s: &mut Combo, c: &Cfg, alpha: f32, prefix: &str, left: bool) {
    if lay_on() {
        draw_lay(boma, s, c, alpha, prefix, left);
        return;
    }
    let cam = hud_cam();
    let (cam_w, cam_h) = (cam[1] - cam[0], cam[2] - cam[3]);
    TEST_T = TEST_T.wrapping_add(1);
    if TEST_T % 240 == 1 {
        log(&format!("caméra : gauche {:.1} droite {:.1} haut {:.1} bas {:.1}", cam[0], cam[1], cam[2], cam[3]));
    }
    if !(cam_w > 1.0 && cam_h > 1.0) {
        return;
    }
    let aspect = cam_w / cam_h;
    let dh = c.size;
    let pop = 1.0 + 0.3 * (s.pop as f32 / POP as f32);
    let text = format!("{}", s.hits);
    let n = text.len().min(3);
    let adv = 0.62 * c.spacing * dh / aspect;
    let hit_w = 0.8 * dh / aspect;
    let width = n as f32 * adv + 0.05 * dh / aspect + hit_w;
    let x0 = if left { c.x } else { 1.0 - c.x - width };
    let y0 = c.y;
    for (k, ch) in text.bytes().take(3).enumerate() {
        let val = (ch - b'0') as i32;
        let d = &mut s.digits[k];
        if d.0 != val {
            kill(boma, &mut d.1);
            d.0 = val;
        }
        let cx = x0 + (k as f32 + 0.5) * adv + 0.19 * dh / aspect;
        let size = dh * cam_h * pop;
        place(boma, &mut d.1, &format!("{}d{}", prefix, val), cam, c, cx, y0 + 0.5 * dh, size, size, alpha);
    }
    for d in s.digits.iter_mut().skip(n) {
        kill(boma, &mut d.1);
        d.0 = -1;
    }
    let hx = x0 + n as f32 * adv + 0.05 * dh / aspect + hit_w * 0.5;
    let hs = 0.8 * dh * cam_h;
    place(boma, &mut s.hit, &format!("{}hit", prefix), cam, c, hx, y0 + 0.65 * dh, hs, hs, alpha);
    let bw = 1.9 * dh;
    let bh = 0.48 * dh;
    let bx = if left { x0 - 0.05 * dh / aspect + 0.5 * bw / aspect } else { x0 + width + 0.05 * dh / aspect - 0.5 * bw / aspect };
    place(boma, &mut s.combo, &format!("{}combo", prefix), cam, c, bx, y0 + 0.88 * dh + 0.5 * bh, bw * cam_h, bh * cam_h, alpha);
}


/// compteur dans le layout (pixels d'un écran 1920 x 1080). Mesuré sur une capture en jeu de l'ancien compteur
/// (en effets) : avec les réglages par défaut, mêmes places et mêmes tailles qu'avant, mais fixe à l'écran.
unsafe fn draw_lay(boma: *mut BattleObjectModuleAccessor, s: &mut Combo, c: &Cfg, alpha: f32, prefix: &str, left: bool) {
    let (sw, sh) = (1920.0f32, 1080.0f32);
    let cam = [0.0, sw, sh, 0.0];
    let d = 1.12 * c.size * sh;
    let pop = 1.0 + 0.3 * (s.pop as f32 / POP as f32);
    let text = format!("{}", s.hits);
    let n = text.len().min(3).max(1);
    let pitch = 0.955 * d * c.spacing;
    // positions depuis le bord du bloc
    let d0 = 0.567 * d;
    let hit_c = d0 + (n as f32 - 1.0) * pitch + 0.86 * d;
    let (cb_w, cb_h) = (2.04 * d, 0.515 * d);
    let right = (hit_c + 0.4 * d).max(cb_w - 0.03 * d);
    let xl = if left { c.x * sw } else { sw * (1.0 - c.x) - right };
    let cb_c = if left { xl - 0.03 * d + cb_w / 2.0 } else { sw * (1.0 - c.x) - cb_w / 2.0 };
    let yt = c.y * sh;
    for (k, ch) in text.bytes().take(3).enumerate() {
        let val = (ch - b'0') as i32;
        let dg = &mut s.digits[k];
        if dg.0 != val {
            kill(boma, &mut dg.1);
            dg.0 = val;
        }
        let size = d * pop;
        place(boma, &mut dg.1, &format!("{}d{}", prefix, val), cam, c, (xl + d0 + k as f32 * pitch) / sw, (yt + 0.64 * d) / sh, size, size, alpha);
    }
    for dg in s.digits.iter_mut().skip(n) {
        kill(boma, &mut dg.1);
        dg.0 = -1;
    }
    place(boma, &mut s.hit, &format!("{}hit", prefix), cam, c, (xl + hit_c) / sw, (yt + 0.83 * d) / sh, 0.79 * d, 0.79 * d, alpha);
    place(boma, &mut s.combo, &format!("{}combo", prefix), cam, c, cb_c / sw, (yt + 1.465 * d) / sh, cb_w, cb_h, alpha);
}

// ------------------------------------------------------------------ jauge de vie (mode Endurance)

/// ancienne jauge en effets : on tue les effets restants
const VIE_FX: &str = "sys_combo_ssbm_ok";
static mut VIE_H: [[u32; 4]; 8] = [[NONE; 4]; 8];
static mut VIE_TRAIL: [f32; 8] = [1.0; 8];
static mut VIE_WAIT: [i32; 8] = [0; 8];
static mut VIE_LOG: [bool; 8] = [false; 8];
/// état lu par le dessin du HUD : vie (0..1), partie « dégâts », et durée de validité (images de dessin)
static mut VIE_RATIO: [f32; 8] = [1.0; 8];
static mut VIE_TTL: [i32; 8] = [0; 8];
static mut VIE_T: [u32; 8] = [0; 8];
/// images restantes du flash blanc (jauge de boss) après un coup
static mut VIE_FLASH: [i32; 8] = [0; 8];
/// vie affichée par la jauge de boss : descend en douceur vers la vraie vie (comme les jauges de boss du jeu)
static mut VIE_SHOW: [f32; 8] = [1.0; 8];
/// durée du clignotement blanc après un coup (images), mesurée sur les jauges de boss du jeu
const FLASH_DUR: i32 = 36;

unsafe fn vie_kill(boma: *mut BattleObjectModuleAccessor, me: usize) {
    for h in VIE_H[me].iter_mut() {
        kill(boma, h);
    }
}

unsafe fn vie_frame(boma: *mut BattleObjectModuleAccessor, me: usize) {
    if me >= 8 {
        return;
    }
    vie_kill(boma, me);
    let c = CFG;
    let mgr = FIGHTER_MANAGER;
    if !c.vie || mgr.is_null() || !FighterUtil::is_hp_mode(boma) {
        VIE_TTL[me] = 0;
        VIE_TRAIL[me] = 1.0;
        return;
    }
    let info = FighterManager::get_fighter_information(mgr, FighterEntryID(me as i32));
    if info.is_null() {
        VIE_TTL[me] = 0;
        return;
    }
    let max = FighterInformation::hit_point_max(info, false);
    let hp = FighterInformation::hit_point(info);
    let mut ratio = if max > 0.0 { (hp / max).clamp(0.0, 1.0) } else { 0.0 };
    if ratio < 0.004 {
        ratio = 0.0;
    }
    if !VIE_LOG[me] {
        VIE_LOG[me] = true;
        log_vie(&format!("jauge de vie : joueur {} PV {:.1}/{:.1}", me + 1, hp, max));
    }
    // partie « dégâts » : reste un moment puis rattrape la vie restante
    let t = &mut VIE_TRAIL[me];
    if ratio >= *t {
        *t = ratio;
        VIE_WAIT[me] = 0;
    } else {
        VIE_WAIT[me] += 1;
        if VIE_WAIT[me] > c.vie_retard {
            *t = (*t - 0.012).max(ratio);
        }
    }
    if ratio < VIE_RATIO[me] - 0.0005 {
        VIE_FLASH[me] = FLASH_DUR;
    } else if VIE_FLASH[me] > 0 {
        VIE_FLASH[me] -= 1;
    }
    // descente fluide : ~10 % de l'écart par image (mesuré sur les jauges de Master Hand / Crazy Hand)
    let sh = &mut VIE_SHOW[me];
    if ratio >= *sh {
        *sh = ratio;
    } else {
        *sh += (ratio - *sh) * 0.1;
        if *sh - ratio < 0.0015 {
            *sh = ratio;
        }
    }
    VIE_RATIO[me] = ratio;
    VIE_T[me] = VIE_T[me].wrapping_add(1);
    VIE_TTL[me] = 20;
}

fn rgb_of(v: i32, def: (u8, u8, u8)) -> (u8, u8, u8) {
    if v < 0 { def } else { (((v >> 16) & 0xff) as u8, ((v >> 8) & 0xff) as u8, (v & 0xff) as u8) }
}

/// couleurs du modèle : (vie, dégâts, fond, contour)
fn vie_palette(c: &Cfg) -> [(u8, u8, u8); 4] {
    let p = match c.vie_style {
        2 => [(0xf8, 0xc8, 0x10), (0xe0, 0x20, 0x20), (0x20, 0x20, 0x28), (0x00, 0x00, 0x00)],
        3 => [(0x38, 0xe0, 0x48), (0xff, 0xff, 0xff), (0x18, 0x18, 0x18), (0x00, 0x00, 0x00)],
        4 => [(0xf2, 0xa0, 0x16), (0xe8, 0x24, 0x1c), (0x05, 0x05, 0x06), (0x8a, 0x8a, 0x8a)],
        5 => [(0xff, 0xff, 0xff), (0xff, 0x2c, 0x5c), (0xff, 0xff, 0xff), (0x00, 0x00, 0x00)],
        // jauge de boss (violet uni) : vie, flash au coup, fond, contour
        // flash au coup = même couleur que la vie (pas d'effet blanc)
        6 => [(0x96, 0x46, 0xeb), (0x96, 0x46, 0xeb), (0x12, 0x0f, 0x16), (0x03, 0x01, 0x02)],
        // jauge de boss or / orange (couleurs du VS) : vie (dégradé, voir GOLD_*), fond brun très sombre, contour brun
        8 => [(0xf4, 0xa4, 0x34), (0xf4, 0xa4, 0x34), (0x1c, 0x0c, 0x04), (0x2c, 0x0c, 0x00)],
        _ => [(0xff, 0xd2, 0x14), (0xf2, 0x1a, 0x14), (0x1a, 0x0f, 0x14), (0x00, 0x00, 0x00)],
    };
    [rgb_of(c.vie_couleur, p[0]), rgb_of(c.vie_couleur_degats, p[1]), rgb_of(c.vie_couleur_fond, p[2]), rgb_of(c.vie_couleur_contour, p[3])]
}

/// réglages effectifs (le modèle donne les valeurs non réglées) : (épaisseur, contour, biseau, nom)
fn vie_dims(c: &Cfg) -> (f32, f32, f32, bool) {
    let strive = c.vie_style == 4;
    let jim = c.vie_style == 5;
    let boss = c.vie_style == 6 || c.vie_style == 8;
    let h = if c.vie_h > 0.0 { c.vie_h } else if strive { 26.0 } else if jim { 32.0 } else { 14.0 };
    let b = if c.vie_bord >= 0.0 { c.vie_bord } else if strive { 5.0 } else if jim { 2.0 } else { 3.0 };
    let s = if c.vie_pente >= 0.0 { c.vie_pente } else if strive { 1.0 } else if boss { 0.87 } else { 0.0 };
    // le nom reste à sa place (avec sa plaque) sauf si vie_nom = 1
    let nom = c.vie_nom == 1;
    (h, b, s, nom)
}

unsafe fn pic_color(pane: &mut skyline::nn::ui2d::Pane, rgb: (u8, u8, u8), relief: bool, k: f32) {
    let pic = pane.as_picture();
    let sc = |v: u8, m: f32| ((v as f32 * m).clamp(0.0, 255.0)) as u8;
    let top = if relief { [sc(rgb.0, 1.18 * k), sc(rgb.1, 1.18 * k), sc(rgb.2, 1.18 * k), 255] } else { [sc(rgb.0, k), sc(rgb.1, k), sc(rgb.2, k), 255] };
    let bot = if relief { [sc(rgb.0, 0.72 * k), sc(rgb.1, 0.72 * k), sc(rgb.2, 0.72 * k), 255] } else { top };
    // ordre des sommets : haut gauche, haut droite, bas gauche, bas droite
    pic.vertex_colors = [top, top, bot, bot];
}

/// part du biseau dans la texture de l'embout (le biseau occupe 46 px sur 64)
const CUT_RUN: f32 = 46.0 / 64.0;

/// une couche de la jauge : rectangle de xa (bord extérieur) à l'embout, puis l'embout biseauté jusqu'à xc.
/// Coordonnées « joueur 1 » (bout intérieur vers +x) ; m = -1 retourne tout (joueur de droite).
unsafe fn vie_layer(bar: &mut skyline::nn::ui2d::Pane, name: &str, xa: f32, xc: f32, hh: f32, cap: f32, m: f32, rgb: (u8, u8, u8), relief: bool, k: f32) {
    use smash::ui2d::SmashPane;
    let len = xc - xa;
    let rn = format!("hb_{}_r", name);
    let cn = format!("hb_{}_c", name);
    if len <= 0.5 {
        if let Some(p) = bar.find_pane_by_name_recursive(&rn) { p.set_visible(false); }
        if let Some(p) = bar.find_pane_by_name_recursive(&cn) { p.set_visible(false); }
        return;
    }
    let ec = if cap > 0.0 { cap.min(len) } else { 0.0 };
    if let Some(p) = bar.find_pane_by_name_recursive(&cn) {
        if ec > 0.0 {
            p.pos_x = m * (xc - ec / 2.0);
            p.pos_y = 0.0;
            p.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
            p.size_x = ec;
            p.size_y = hh;
            p.scale_x = -m;
            p.set_visible(true);
            pic_color(p, rgb, relief, k);
        } else {
            p.set_visible(false);
        }
    }
    if let Some(p) = bar.find_pane_by_name_recursive(&rn) {
        let xb = xc - ec;
        if xb - xa > 0.25 {
            p.pos_x = m * (xa + xb) / 2.0;
            p.pos_y = 0.0;
            p.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
            p.size_x = xb - xa;
            p.size_y = hh;
            p.set_visible(true);
            pic_color(p, rgb, relief, k);
        } else {
            p.set_visible(false);
        }
    }
}

/// position d'origine de la jauge et du nom dans le layout (pour vie_dx / vie_dy et pour remettre le nom)
static mut VIE_BASE: [[f32; 2]; 8] = [[f32::NAN; 2]; 8];
static mut NAME_BASE: [[f32; 2]; 8] = [[f32::NAN; 2]; 8];
static mut NAME_MOVED: [bool; 8] = [false; 8];

/// « VS » (dans le conteneur hpbar du joueur 1) : place fixe à l'écran, seulement à 2 joueurs
unsafe fn vs_draw(bar: &mut skyline::nn::ui2d::Pane, k: usize, c: &Cfg) {
    use smash::ui2d::SmashPane;
    let Some(p) = bar.find_pane_by_name_recursive("hb_vs") else { return };
    let actifs = VIE_TTL.iter().take(4).filter(|t| **t > 0).count();
    if k != 0 || !c.vs || actifs != 2 {
        p.set_visible(false);
        return;
    }
    // position d'origine dans le layout (centre de l'écran, entre les jauges), quel que soit le décalage du conteneur
    p.pos_x = 621.0 + c.vs_dx - (bar.pos_x - VIE_BASE[k][0]);
    p.pos_y = 49.8 + c.vs_dy - (bar.pos_y - VIE_BASE[k][1]);
    p.flags |= 1 << 4; // IsGlobalMatrixDirty
    p.size_x = 100.0 * c.vs_taille;
    p.size_y = 100.0 * c.vs_taille;
    p.set_visible(true);
}

unsafe fn vie_draw_hud(root: &skyline::nn::ui2d::Pane) {
    use smash::ui2d::SmashPane;
    let c = CFG;
    let pal = vie_palette(&c);
    let (h, b, s, nom) = vie_dims(&c);
    for k in 0..4usize {
        let pname = format!("p{}", k + 1);
        let Some(panel) = root.find_pane_by_name_recursive(&pname) else { continue };
        let Some(bar) = panel.find_pane_by_name_recursive("hpbar") else { continue };
        let show = c.vie && VIE_TTL[k] > 0;
        if VIE_TTL[k] > 0 {
            VIE_TTL[k] -= 1;
        }
        let name_pane = panel.find_pane_by_name_recursive("set_txt_00");
        let mut jm = panel.find_pane_by_name_recursive("hpjm");
        if !show || c.vie_style != 5 {
            if let Some(j) = jm.as_mut() { j.set_visible(false); }
        }
        let mut mh = panel.find_pane_by_name_recursive("hpmha");
        if !show || c.vie_style != 7 {
            if let Some(j) = mh.as_mut() { j.set_visible(false); }
        }
        if !show {
            bar.set_visible(false);
            if NAME_MOVED[k] {
                if let Some(t) = name_pane {
                    t.pos_x = NAME_BASE[k][0];
                    t.pos_y = NAME_BASE[k][1];
                    t.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
                }
                for nb in ["name_bg", "name_bg_line"] {
                    if let Some(p) = panel.find_pane_by_name_recursive(nb) { p.set_visible(true); }
                }
                NAME_MOVED[k] = false;
            }
            continue;
        }
        if VIE_BASE[k][0].is_nan() {
            VIE_BASE[k] = [bar.pos_x, bar.pos_y];
        }
        bar.pos_x = VIE_BASE[k][0] + c.vie_dx;
        bar.pos_y = VIE_BASE[k][1] + c.vie_dy;
        bar.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
        bar.set_visible(true);
        // joueur de gauche (portrait à gauche) : bout biseauté à droite ; joueur de droite : en miroir.
        // Dans le layout, l'embout du joueur de gauche est retourné (échelle -1).
        if VIE_M[k] == 0.0 {
            VIE_M[k] = match bar.find_pane_by_name_recursive("hb_fl_c") {
                Some(p) => if p.scale_x < 0.0 { 1.0 } else { -1.0 },
                None => 1.0,
            };
        }
        let m = VIE_M[k];
        let w = if c.vie_w > 0.0 { c.vie_w } else if c.vie_style == 5 { 606.0 } else if c.vie_style >= 6 { 510.0 } else { 400.0 };
        if c.vie_style == 7 {
            // jauge « My Hero » (conteneur hpmha) ; hpbar reste affiché (sans ses couches) pour le VS
            bar.pos_x = VIE_BASE[k][0];
            bar.pos_y = VIE_BASE[k][1];
            bar.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
            for n in ["hb_fr_r", "hb_fr_c", "hb_bk_r", "hb_bk_c", "hb_dm_r", "hb_dm_c", "hb_fl_r", "hb_fl_c"] {
                if let Some(p) = bar.find_pane_by_name_recursive(n) { p.set_visible(false); }
            }
            if let Some(j) = mh {
                mha_draw(j, k, m, w, &c);
            }
            vie_name(panel, bar, k, m, w, nom);
            vs_draw(bar, k, &c);
            continue;
        }
        if c.vie_style == 6 || c.vie_style == 8 {
            // la jauge de boss se place elle-même (vie_dx vers le centre) : conteneur à sa place d'origine
            bar.pos_x = VIE_BASE[k][0];
            bar.pos_y = VIE_BASE[k][1];
            bar.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
            boss_draw(bar, k, m, w, h, b, s, &c, &pal);
            vie_name(panel, bar, k, m, w, nom);
            vs_draw(bar, k, &c);
            continue;
        }
        if c.vie_style == 5 {
            // jauge texturée « Jimmles HUD »
            bar.set_visible(false);
            if let Some(j) = jm {
                jm_draw(j, k, w, &c, &pal);
            }
            vie_name(panel, bar, k, m, w, nom);
            continue;
        }
        let ratio = VIE_RATIO[k];
        let trail = VIE_TRAIL[k].max(ratio);
        let blink = if ratio > 0.0 && ratio <= 0.2 { 0.8 + 0.2 * ((VIE_T[k] as f32) * 0.25).sin() } else { 1.0 };
        // bout intérieur : milieu du biseau à w/2, point le plus avancé (en bas) à w/2 + s·h/2
        let xc = w / 2.0 + s * h / 2.0;
        let cap = if s > 0.0 { s * h / CUT_RUN } else { 0.0 };
        let hf = h + 2.0 * b;
        let xcf = w / 2.0 + s * h / 2.0 + b * (1.0 + s * s).sqrt() + s * b;
        let capf = if s > 0.0 { s * hf / CUT_RUN } else { 0.0 };
        vie_layer(bar, "fr", -w / 2.0 - b, if b > 0.0 { xcf } else { -w / 2.0 }, hf, capf, m, pal[3], c.vie_relief, 1.0);
        vie_layer(bar, "bk", -w / 2.0, xc, h, cap, m, pal[2], c.vie_relief, 1.0);
        let xa_t = -w / 2.0 + (1.0 - trail) * w;
        let xa_f = -w / 2.0 + (1.0 - ratio) * w;
        vie_layer(bar, "dm", if trail > ratio { xa_t } else { xc }, xc, h, cap, m, pal[1], c.vie_relief, 1.0);
        vie_layer(bar, "fl", if ratio > 0.0 { xa_f } else { xc }, xc, h, cap, m, pal[0], c.vie_relief, blink);
        vie_name(panel, bar, k, m, w, nom);
        vs_draw(bar, k, &c);
    }
}

unsafe fn pane_set(p: &mut skyline::nn::ui2d::Pane, x: f32, y: f32, sx: f32, sy: f32, w: f32, h: f32, rgb: (u8, u8, u8), relief: bool) {
    p.pos_x = x;
    p.pos_y = y;
    p.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
    p.size_x = w;
    p.size_y = h;
    p.scale_x = sx;
    p.scale_y = sy;
    p.set_visible(true);
    pic_color(p, rgb, relief, 1.0);
}

static mut BOSS_VU: [bool; 8] = [false; 8];

/// Jauge de boss (vie_style 6) : parallélogramme fin penché aux deux bouts, contour noir épais aux bouts,
/// pas de traînée : la barre se vide et clignote en blanc au coup.
/// Coordonnées le long de la jauge (d) : 0 = centre du conteneur, + = vers le centre de l'écran (x = m·d).
/// Panneaux : fr_r + fr_c (contour + bout intérieur), dm_c (bout extérieur du contour, retourné),
/// bk_r + bk_c (fond), fl_r + fl_c (vie) ; dm_r inutilisé.
/// dégradé de la vie en style 8 (mêmes couleurs que le VS)
const GOLD_TOP: (u8, u8, u8) = (0xff, 0xbe, 0x46);
const GOLD_BOT: (u8, u8, u8) = (0xe8, 0x84, 0x20);

unsafe fn boss_draw(bar: &mut skyline::nn::ui2d::Pane, k: usize, m: f32, w: f32, h: f32, b: f32, s: f32, c: &Cfg, pal: &[(u8, u8, u8); 4]) {
    use smash::ui2d::SmashPane;
    bar.set_visible(true);
    if !BOSS_VU[k] {
        BOSS_VU[k] = true;
        log_vie(&format!("jauge de boss : joueur {} m={} conteneur ({:.0},{:.0}) w={:.0} h={:.0}", k + 1, m, bar.pos_x, bar.pos_y, w, h));
    }
    // emplacement de base (sous les noms, sur les traits rouges) + réglages
    let d_o = 38.0 + c.vie_dx;
    let y = 47.5 + c.vie_dy;
    let d_i = d_o + w;
    let be = 2.2 * b;
    let ho = h + 2.0 * b;
    // le pane du bout a son biseau sur 46/64 de sa largeur, le reste est plein
    let run_o = s * ho;
    let (ox0, ox1) = (d_o - be, d_i + be);
    if let Some(p) = bar.find_pane_by_name_recursive("hb_dm_r") {
        p.set_visible(false);
    }
    // contour : haut de ox0 à ox1, bas décalé de s·ho vers le centre
    if let Some(p) = bar.find_pane_by_name_recursive("hb_fr_r") {
        let (a, z) = (ox0 + run_o, ox1);
        pane_set(p, m * (a + z) / 2.0, y, 1.0, 1.0, z - a, ho, pal[3], false);
    }
    let e_o = run_o / CUT_RUN;
    if let Some(p) = bar.find_pane_by_name_recursive("hb_fr_c") {
        if run_o > 0.1 {
            let z = ox1 + run_o;
            pane_set(p, m * (z - e_o / 2.0), y, -m, 1.0, e_o, ho, pal[3], false);
        } else {
            p.set_visible(false);
        }
    }
    if let Some(p) = bar.find_pane_by_name_recursive("hb_bk_c") {
        if run_o > 0.1 {
            // bout extérieur : même texture tournée d'un demi-tour (le haut dépasse vers l'extérieur)
            pane_set(p, m * (ox0 + e_o / 2.0), y, m, -1.0, e_o, ho, pal[3], false);
        } else {
            p.set_visible(false);
        }
    }
    // intérieur (fond et vie) : hauteur h, décalé de s·b en haut et s·(b+h) en bas
    let top = s * b;
    let bot = s * (b + h);
    let run = s * h;
    let e = run / CUT_RUN;
    if let Some(p) = bar.find_pane_by_name_recursive("hb_bk_r") {
        let (a, z) = (d_o + bot, d_i + top);
        pane_set(p, m * (a + z) / 2.0, y, 1.0, 1.0, z - a, h, pal[2], false);
    }
    // vie : frontière verticale ; elle se vide du côté du portrait vers le centre.
    // Pleine, elle commence penchée comme le contour : hb_dm_c sert de bout extérieur penché de la vie
    // (dessiné après le contour extérieur hb_bk_c ; le fond garde un bout droit, caché par le contour noir).
    let ratio = VIE_SHOW[k];
    // après un coup : clignote en blanc (2 images blanches, 2 normales) pendant FLASH_DUR images
    let fl = VIE_FLASH[k];
    let blanc = c.vie_clignote && fl > 0 && ((FLASH_DUR - fl) / 2) % 2 == 1;
    let col = if blanc { (0xff, 0xff, 0xff) } else if VIE_FLASH[k] > 0 { pal[1] } else { pal[0] };
    // style 8 : dégradé or (haut) -> orange (bas) comme le VS, sauf si vie_couleur est réglée
    let grad = c.vie_style == 8 && c.vie_couleur < 0 && !blanc;
    let gt = [GOLD_TOP.0, GOLD_TOP.1, GOLD_TOP.2, 255];
    let gb = [GOLD_BOT.0, GOLD_BOT.1, GOLD_BOT.2, 255];
    let start = d_o + top + (1.0 - ratio) * w;
    if let Some(p) = bar.find_pane_by_name_recursive("hb_dm_c") {
        if ratio > 0.0 && run > 0.1 && start < d_o + top + run * 0.5 {
            let xl = d_o + top;
            pane_set(p, m * (xl + e / 2.0), y, m, -1.0, e, h, col, false);
            if grad {
                // retourné verticalement : haut et bas inversés
                pic_rgba(p, gb, gb, gt, gt);
            }
        } else {
            p.set_visible(false);
        }
    }
    let bnd = start.max(d_o + bot);
    if let Some(p) = bar.find_pane_by_name_recursive("hb_fl_r") {
        let z = d_i + top;
        if ratio > 0.0 && z - bnd > 0.25 {
            pane_set(p, m * (bnd + z) / 2.0, y, 1.0, 1.0, z - bnd, h, col, false);
            if grad {
                pic_rgba(p, gt, gt, gb, gb);
            }
        } else {
            p.set_visible(false);
        }
    }
    if let Some(p) = bar.find_pane_by_name_recursive("hb_fl_c") {
        if ratio > 0.0 && run > 0.1 {
            let z = d_i + bot;
            pane_set(p, m * (z - e / 2.0), y, -m, 1.0, e, h, col, false);
            if grad {
                pic_rgba(p, gt, gt, gb, gb);
            }
        } else {
            p.set_visible(false);
        }
    }
}

unsafe fn pic_rgba(p: &mut skyline::nn::ui2d::Pane, tl: [u8; 4], tr: [u8; 4], bl: [u8; 4], br: [u8; 4]) {
    let pic = p.as_picture();
    pic.vertex_colors = [tl, tr, bl, br];
}

fn rgba(c: (f32, f32, f32), k: f32, a: u8) -> [u8; 4] {
    let s = |v: f32| (v * k).clamp(0.0, 255.0) as u8;
    [s(c.0), s(c.1), s(c.2), a]
}

/// une couche « My Hero » : parallélogramme (rectangle + embout intérieur + embout extérieur retourné).
/// d : le long de la jauge (+ = vers le centre de l'écran, x = m·d) ; y_up : centre vertical (unités du HUD, + = haut).
/// xl / xr : bords haut de la couche ; run : décalage du bas vers le centre (pente) ; cols : couleur au bout extérieur / intérieur.
unsafe fn mha_layer(cont: &mut skyline::nn::ui2d::Pane, n: &str, m: f32, xl: f32, xr: f32, run: f32, y_up: f32, h: f32,
                    c_out: (f32, f32, f32), c_in: (f32, f32, f32), dl: f32, len: f32, top: f32, bot: f32, a: u8, outer_cap: bool) {
    use smash::ui2d::SmashPane;
    let col = |d: f32| {
        let t = ((d - dl) / len.max(1.0)).clamp(0.0, 1.0);
        (c_out.0 + (c_in.0 - c_out.0) * t, c_out.1 + (c_in.1 - c_out.1) * t, c_out.2 + (c_in.2 - c_out.2) * t)
    };
    let e = run / CUT_RUN;
    if let Some(p) = cont.find_pane_by_name_recursive(&format!("hm_{}_r", n)) {
        let (a0, z0) = (xl + run, xr);
        if z0 - a0 > 0.25 {
            pane_geom(p, m * (a0 + z0) / 2.0, y_up, 1.0, 1.0, z0 - a0, h);
            let (cl, cr) = if m > 0.0 { (col(a0), col(z0)) } else { (col(z0), col(a0)) };
            pic_rgba(p, rgba(cl, top, a), rgba(cr, top, a), rgba(cl, bot, a), rgba(cr, bot, a));
        } else {
            p.set_visible(false);
        }
    }
    if let Some(p) = cont.find_pane_by_name_recursive(&format!("hm_{}_i", n)) {
        if run > 0.1 && xr - xl > 0.25 {
            let z = xr + run;
            pane_geom(p, m * (z - e / 2.0), y_up, -m, 1.0, e, h);
            let c = col(xr);
            pic_rgba(p, rgba(c, top, a), rgba(c, top, a), rgba(c, bot, a), rgba(c, bot, a));
        } else {
            p.set_visible(false);
        }
    }
    if let Some(p) = cont.find_pane_by_name_recursive(&format!("hm_{}_o", n)) {
        if outer_cap && run > 0.1 {
            pane_geom(p, m * (xl + e / 2.0), y_up, m, -1.0, e, h);
            let c = col(xl);
            // retourné verticalement : haut et bas inversés
            pic_rgba(p, rgba(c, bot, a), rgba(c, bot, a), rgba(c, top, a), rgba(c, top, a));
        } else {
            p.set_visible(false);
        }
    }
}

unsafe fn pane_geom(p: &mut skyline::nn::ui2d::Pane, x: f32, y: f32, sx: f32, sy: f32, w: f32, h: f32) {
    p.pos_x = x;
    p.pos_y = y;
    p.flags |= 1 << 4; // IsGlobalMatrixDirty
    p.size_x = w;
    p.size_y = h;
    p.scale_x = sx;
    p.scale_y = sy;
    p.set_visible(true);
}

/// Jauge « My Hero One's Justice » (vie_style 7), version de la 1re simulation : droite, bouts penchés,
/// cadre noir / fine ligne claire / noir, vie jaune, dégâts récents en rouge, fond bleu nuit translucide.
unsafe fn mha_draw(cont: &mut skyline::nn::ui2d::Pane, k: usize, m: f32, w: f32, c: &Cfg) {
    cont.set_visible(true);
    if MHA_BASE[k][0].is_nan() {
        MHA_BASE[k] = [cont.pos_x, cont.pos_y];
    }
    cont.pos_x = MHA_BASE[k][0];
    cont.pos_y = MHA_BASE[k][1];
    cont.rot_z = 0.0; // droite, comme la simulation choisie
    cont.flags |= 1 << 4;
    let h = if c.vie_h > 0.0 { c.vie_h } else { 21.0 };
    let kk = 0.55; // pente des bouts
    let d_o = 38.0 + c.vie_dx;
    let y0 = 37.0 + c.vie_dy; // centre de la vie (unités du HUD, + = haut)
    // couches du cadre (épaisseur haut, bas, bout extérieur, bout intérieur), de l'extérieur vers l'intérieur
    let frame: [(&str, f32, f32, f32, f32, (f32, f32, f32)); 3] = [
        ("ob", 2.9, 2.9, 7.0, 7.0, (8.0, 8.0, 10.0)),
        ("gl", 2.1, 2.1, 2.5, 2.5, (214.0, 206.0, 206.0)),
        ("dk", 2.5, 2.5, 4.6, 4.6, (10.0, 9.0, 12.0)),
    ];
    let tt: f32 = frame.iter().map(|f| f.1).sum();
    let bb: f32 = frame.iter().map(|f| f.2).sum();
    let eo: f32 = frame.iter().map(|f| f.3).sum();
    let ei: f32 = frame.iter().map(|f| f.4).sum();
    let ytop = -h / 2.0 - tt; // y vers le bas, 0 = centre de la vie
    let ybot = h / 2.0 + bb;
    // une couche décrite comme dans la simulation : (t, b, eo, ei) cumulés, x de -EO+eo à L+EI-ei
    let geom = |t: f32, b: f32, e_o: f32, e_i: f32| {
        let y1 = ytop + t;
        let y2 = ybot - b;
        let xl = d_o + (-eo + e_o) + kk * t;
        let xr = d_o + (w + ei - e_i) + kk * t;
        (xl, xr, kk * (y2 - y1), y0 - (y1 + y2) / 2.0, y2 - y1)
    };
    // pas d'ombre portée (version de la simulation choisie)
    {
        use smash::ui2d::SmashPane;
        for n in ["hm_sh_r", "hm_sh_i", "hm_sh_o"] {
            if let Some(p) = cont.find_pane_by_name_recursive(n) { p.set_visible(false); }
        }
    }
    let (mut t, mut b, mut e_o, mut e_i) = (0.0, 0.0, 0.0, 0.0);
    for (n, ft, fb, feo, fei, col) in frame.iter() {
        let (xl, xr, run, yc, hh) = geom(t, b, e_o, e_i);
        mha_layer(cont, n, m, xl, xr, run, yc, hh, *col, *col, 0.0, 1.0, 1.0, 1.0, 255, true);
        t += ft; b += fb; e_o += feo; e_i += fei;
    }
    // intérieur : fond sombre translucide, dégâts récents (rouge), vie
    let (xl, xr, run, yc, hh) = geom(tt, bb, eo, ei);
    let bk = match c.vie_couleur_fond { v if v >= 0 => hexc(v), _ => (16.0, 38.0, 60.0) };
    mha_layer(cont, "bk", m, xl, xr, run, yc, hh, bk, bk, xl, w, 1.0, 1.0, 191, true);
    let ratio = VIE_RATIO[k];
    let trail = VIE_TRAIL[k].max(ratio);
    let mid = xl + run / 2.0; // frontière verticale prise à mi-hauteur
    let rouge = match c.vie_couleur_degats { v if v >= 0 => hexc(v), _ => (222.0, 6.0, 12.0) };
    let bt = (mid + (1.0 - trail) * w).max(xl + run);
    if trail > ratio && ratio < 1.0 {
        mha_layer(cont, "tr", m, bt - run, xr, run, yc, hh, rouge, rouge, xl, w, 1.0, 0.75, 255, false);
    } else {
        mha_layer(cont, "tr", m, xr, xr, 0.0, yc, hh, rouge, rouge, xl, w, 1.0, 1.0, 255, false);
    }
    let (c_out, c_in) = match c.vie_couleur { v if v >= 0 => (hexc(v), hexc(v)), _ => ((253.0, 214.0, 48.0), (253.0, 214.0, 48.0)) };
    let bf = (mid + (1.0 - ratio) * w).max(xl + run);
    if ratio > 0.0 {
        mha_layer(cont, "fl", m, bf - run, xr, run, yc, hh, c_out, c_in, xl, w, 1.04, 0.92, 255, false);
    } else {
        mha_layer(cont, "fl", m, xr, xr, 0.0, yc, hh, c_out, c_in, xl, w, 1.0, 1.0, 255, false);
    }
}

fn hexc(v: i32) -> (f32, f32, f32) {
    (((v >> 16) & 0xff) as f32, ((v >> 8) & 0xff) as f32, (v & 0xff) as f32)
}

static mut MHA_BASE: [[f32; 2]; 8] = [[f32::NAN; 2]; 8];

/// nom du perso : dans la jauge (vie_nom = 1) ou à sa place d'origine
unsafe fn vie_name(panel: &skyline::nn::ui2d::Pane, bar: &skyline::nn::ui2d::Pane, k: usize, m: f32, w: f32, nom: bool) {
    use smash::ui2d::SmashPane;
    let name_pane = panel.find_pane_by_name_recursive("set_txt_00");
    // nom du perso dans la jauge, du côté du portrait
        if nom {
            if let Some(t) = name_pane {
                if !NAME_MOVED[k] {
                    NAME_BASE[k] = [t.pos_x, t.pos_y];
                    NAME_MOVED[k] = true;
                }
                let outer = bar.pos_x - m * w / 2.0;
                let pad = 10.0;
                let ox = t.base_position & 3;
                let oy = (t.base_position >> 2) & 3;
                let (sw, sh) = (t.size_x, t.size_y);
                let left = if m > 0.0 { outer + pad } else { outer - pad - sw };
                t.pos_x = match ox { 1 => left, 2 => left + sw, _ => left + sw / 2.0 };
                t.pos_y = match oy { 1 => bar.pos_y + sh / 2.0, 2 => bar.pos_y - sh / 2.0, _ => bar.pos_y };
                t.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
            }
            for nb in ["name_bg", "name_bg_line"] {
                if let Some(p) = panel.find_pane_by_name_recursive(nb) { p.set_visible(false); }
            }
        } else if NAME_MOVED[k] {
            if let Some(t) = name_pane {
                t.pos_x = NAME_BASE[k][0];
                t.pos_y = NAME_BASE[k][1];
                t.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
            }
            for nb in ["name_bg", "name_bg_line"] {
                if let Some(p) = panel.find_pane_by_name_recursive(nb) { p.set_visible(true); }
            }
            NAME_MOVED[k] = false;
        }
}

// ------------------------------------------------------------------ jauge « Jimmles HUD » (textures du mod)

/// tranches de la vie et des dégâts (chacune montre sa part de la texture)
const JM_N: usize = 48;
/// proportions de la texture (1024 x 95)
const JM_RATIO: f32 = 95.0 / 1024.0;

fn tint(c: (u8, u8, u8), k: f32) -> [u8; 4] {
    [(c.0 as f32 * k).clamp(0.0, 255.0) as u8, (c.1 as f32 * k).clamp(0.0, 255.0) as u8, (c.2 as f32 * k).clamp(0.0, 255.0) as u8, 255]
}

/// tranches de la grille [0, w] montrées sur [xa, xb] (repère : 0 = bout côté portrait)
unsafe fn jm_slices(j: &mut skyline::nn::ui2d::Pane, pre: &str, w: f32, h: f32, xa: f32, xb: f32, col: [u8; 4]) {
    use smash::ui2d::SmashPane;
    let sw = w / JM_N as f32;
    for i in 0..JM_N {
        let Some(p) = j.find_pane_by_name_recursive(&format!("{}_{:02}", pre, i)) else { continue };
        let s0 = (sw * i as f32).max(xa);
        let s1 = (sw * (i + 1) as f32).min(xb);
        if s1 - s0 <= 0.05 {
            p.set_visible(false);
            continue;
        }
        p.pos_x = (s0 + s1) / 2.0;
        p.pos_y = 0.0;
        p.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
        p.size_x = s1 - s0 + 0.4;
        p.size_y = h;
        p.set_visible(true);
        p.as_picture().vertex_colors = [col, col, col, col];
    }
}

static mut JM_BASE: [[f32; 2]; 8] = [[f32::NAN; 2]; 8];

unsafe fn jm_draw(j: &mut skyline::nn::ui2d::Pane, k: usize, w: f32, c: &Cfg, pal: &[(u8, u8, u8); 4]) {
    use smash::ui2d::SmashPane;
    if JM_BASE[k][0].is_nan() {
        JM_BASE[k] = [j.pos_x, j.pos_y];
    }
    // le conteneur est retourné (échelle -1) pour le joueur de droite : vie_dx suit le côté de l'écran
    j.pos_x = JM_BASE[k][0] + c.vie_dx;
    j.pos_y = JM_BASE[k][1] + c.vie_dy;
    j.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
    j.set_visible(true);
    let h = if c.vie_h > 0.0 { c.vie_h } else { w * JM_RATIO };
    let ratio = VIE_RATIO[k];
    let trail = VIE_TRAIL[k].max(ratio);
    let blink = if ratio > 0.0 && ratio <= 0.2 { 0.8 + 0.2 * ((VIE_T[k] as f32) * 0.25).sin() } else { 1.0 };
    if let Some(p) = j.find_pane_by_name_recursive("jm_back") {
        p.pos_x = w / 2.0;
        p.pos_y = 0.0;
        p.flags |= 1 << 4; // IsGlobalMatrixDirty : recalcul de la position
        p.size_x = w;
        p.size_y = h;
        p.set_visible(true);
        p.as_picture().vertex_colors = [tint(pal[2], 1.0); 4];
    }
    // la vie se vide du côté du portrait (0) vers le centre (w)
    let xa_f = (1.0 - ratio) * w;
    let xa_t = (1.0 - trail) * w;
    jm_slices(j, "jm_d", w, h, xa_t, if trail > ratio { xa_f } else { xa_t }, tint(pal[1], 1.0));
    jm_slices(j, "jm_f", w, h, if ratio > 0.0 { xa_f } else { w }, w, tint(pal[0], blink));
}

/// sens de chaque jauge (1 = biseau à droite, -1 = à gauche), lu une fois dans le layout
static mut VIE_M: [f32; 8] = [0.0; 8];

/// dessin d'un layout (nn::ui2d::Layout::Draw, même fonction que le Training Modpack)
#[skyline::hook(offset = 0x4b620)]
unsafe fn layout_draw_hook(layout: *mut skyline::nn::ui2d::Layout, draw_info: u64, cmd_buffer: u64) {
    if !layout.is_null() && !(*layout).root_pane.is_null() && !(*layout).layout_name.is_null() {
        let name = std::ffi::CStr::from_ptr((*layout).layout_name);
        if name.to_bytes() == b"info_melee" {
            if !VIE_DRAW_VU {
                VIE_DRAW_VU = true;
                log_vie(&format!("jauge de vie : HUD info_melee dessiné (vie = {}, style {})", CFG.vie as u8, CFG.vie_style));
            }
            vie_draw_hud(&*(*layout).root_pane);
            chud_draw(&*(*layout).root_pane);
        }
    }
    call_original!(layout, draw_info, cmd_buffer);
}

static mut VIE_DRAW_VU: bool = false;

/// début de Layout::Draw en 13.0.4 (aiguille du Training Modpack)
const DRAW_NEEDLE: [u8; 32] = [
    0x08, 0x0c, 0x40, 0xf9, 0xc8, 0x03, 0x00, 0xb4, 0xff, 0x83, 0x01, 0xd1, 0xf5, 0x1b, 0x00, 0xf9,
    0xf4, 0x4f, 0x04, 0xa9, 0xfd, 0x7b, 0x05, 0xa9, 0xfd, 0x43, 0x01, 0x91, 0xf4, 0x03, 0x00, 0xaa,
];

unsafe fn install_layout_hook() {
    let text = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as *const u8;
    let at = std::slice::from_raw_parts(text.add(0x4b620), 32);
    let first = u32::from_le_bytes([at[0], at[1], at[2], at[3]]);
    let second = u32::from_le_bytes([at[4], at[5], at[6], at[7]]);
    // soit la fonction d'origine, soit déjà détournée par un autre plugin (Training Modpack…) :
    // skyline écrit « b » (cible proche) ou « LDR X17, #8 ; BR X17 » (cible lointaine, cas des plugins),
    // précédé d'un NOP si l'adresse n'est pas alignée sur 8
    const LDR_X17: u32 = 0x5800_0051;
    const NOP: u32 = 0xd503_201f;
    let deja = (first & 0xfc00_0000) == 0x1400_0000 || first == LDR_X17 || (first == NOP && second == LDR_X17);
    if at == DRAW_NEEDLE || deja {
        skyline::install_hook!(layout_draw_hook);
        log_vie(&format!("jauge de vie : dessin du HUD détourné (0x4b620, {})", if deja { "après un autre plugin" } else { "fonction d'origine" }));
    } else {
        log_vie(&format!("jauge de vie : Layout::Draw introuvable ({:08x} {:08x}), jauge désactivée", first, second));
    }
}

// ------------------------------------------------------------------ KO en Endurance à chaque stock

/// images depuis que les PV sont à 0 (-1 = PV > 0)
static mut KO_ZERO: [i32; 8] = [-1; 8];
/// images depuis le KO retardé (-1 = aucun)
static mut KO_T: [i32; 8] = [-1; 8];
/// laisse passer la vraie mort (fin du délai)
static mut KO_ALLOW: [bool; 8] = [false; 8];
/// commandes coupées par le KO retardé (à rendre à la réapparition)
static mut KO_OFF: [bool; 8] = [false; 8];

unsafe fn hp_of(me: usize) -> Option<f32> {
    let mgr = FIGHTER_MANAGER;
    if mgr.is_null() {
        return None;
    }
    let info = FighterManager::get_fighter_information(mgr, FighterEntryID(me as i32));
    if info.is_null() {
        return None;
    }
    Some(FighterInformation::hit_point(info))
}

/// le jeu met le perso en « mort » : à 0 PV sur une stock qui n'est pas la dernière, il disparaît tout de suite.
/// On le remplace par une éjection (le coup reçu) ; la vraie mort arrive ko_duree images plus tard.
/// (À la dernière stock, le jeu fait déjà l'éjection au ralenti : la mort arrive bien après les PV à 0, on la laisse passer.)
#[skyline::hook(replace = smash::lua2cpp::L2CFighterCommon_status_pre_Dead)]
unsafe fn status_pre_dead_hook(fighter: &mut L2CFighterCommon) -> L2CValue {
    let boma = fighter.module_accessor;
    let c = CFG;
    if c.ko && utility::get_category(&mut *boma) == *BATTLE_OBJECT_CATEGORY_FIGHTER && FighterUtil::is_hp_mode(boma) {
        let me = entry(boma);
        if me < 8 {
            if KO_ALLOW[me] {
                KO_ALLOW[me] = false;
                KO_T[me] = -1;
                return call_original!(fighter);
            }
            let hp = hp_of(me).unwrap_or(1.0);
            let fresh = hp <= 0.0 && KO_ZERO[me] <= 5;
            if KO_T[me] >= 0 || fresh {
                if KO_T[me] < 0 {
                    KO_T[me] = 0;
                    // plus aucune commande (ni bouger, ni sauter, ni attaquer) jusqu'à la disparition
                    ControlModule::set_off(boma, true);
                    if c.ko_ralenti > 0 {
                        SlowModule::set_whole(boma, c.ko_ralenti_force as u8, c.ko_ralenti);
                    }
                    log(&format!("KO Endurance retardé : joueur {}", me + 1));
                }
                StatusModule::set_status_kind_interrupt(boma, *FIGHTER_STATUS_KIND_DAMAGE_FLY);
                return 1.into();
            }
        }
    }
    call_original!(fighter)
}

static mut LAYOUT_HOOK_POSE: bool = false;

/// le Training Modpack cherche les octets d'origine de Layout::Draw dans son main : s'il est installé,
/// on attend qu'il ait fini (chargement de common) avant de détourner la fonction
fn training_modpack_present() -> bool {
    ["sd:/atmosphere/contents/01006A800016E000/romfs/skyline/plugins/libtraining_modpack.nro",
     "sd:/atmosphere/contents/01006a800016e000/romfs/skyline/plugins/libtraining_modpack.nro"]
        .iter()
        .any(|p| std::path::Path::new(p).exists())
}

fn nro_hook(info: &skyline::nro::NroInfo) {
    if info.name == "common" {
        skyline::install_hooks!(status_pre_dead_hook);
        // Layout::Draw détourné seulement ici, après le main de tous les plugins :
        // le Training Modpack cherche les octets d'origine de Layout::Draw dans son main
        // et plante (« Failed to find offset for DRAW ») s'ils sont déjà modifiés.
        unsafe {
            if !LAYOUT_HOOK_POSE {
                LAYOUT_HOOK_POSE = true;
                install_layout_hook();
            }
        }
    }
}

unsafe fn ko_frame(boma: *mut BattleObjectModuleAccessor, me: usize) {
    if me >= 8 {
        return;
    }
    let status = StatusModule::status_kind(boma);
    if status == *FIGHTER_STATUS_KIND_REBIRTH || status == *FIGHTER_STATUS_KIND_ENTRY || !sv_information::is_ready_go() {
        if KO_T[me] >= 0 || KO_OFF[me] {
            ControlModule::set_off(boma, false);
            KO_OFF[me] = false;
        }
        KO_T[me] = -1;
        KO_ALLOW[me] = false;
    }
    let hp = if FighterUtil::is_hp_mode(boma) { hp_of(me).unwrap_or(1.0) } else { 1.0 };
    if hp <= 0.0 {
        KO_ZERO[me] = KO_ZERO[me].max(0) + 1;
    } else {
        KO_ZERO[me] = -1;
    }
    if KO_T[me] < 0 {
        return;
    }
    if status == *FIGHTER_STATUS_KIND_DEAD {
        return;
    }
    KO_OFF[me] = true;
    ControlModule::set_off(boma, true);
    KO_T[me] += 1;
    if KO_T[me] >= CFG.ko_duree {
        KO_ALLOW[me] = true;
        StatusModule::change_status_force(boma, *FIGHTER_STATUS_KIND_DEAD, false);
        return;
    }
    // le corps reste inerte : éjecté, il retombe et reste au sol (on peut encore le frapper)
    let inert = [
        *FIGHTER_STATUS_KIND_DAMAGE_FLY, *FIGHTER_STATUS_KIND_DAMAGE_FLY_ROLL, *FIGHTER_STATUS_KIND_DAMAGE_FLY_METEOR,
        *FIGHTER_STATUS_KIND_DAMAGE_FLY_REFLECT_LR, *FIGHTER_STATUS_KIND_DAMAGE_FLY_REFLECT_U, *FIGHTER_STATUS_KIND_DAMAGE_FLY_REFLECT_D,
        *FIGHTER_STATUS_KIND_DAMAGE_FALL, *FIGHTER_STATUS_KIND_DAMAGE, *FIGHTER_STATUS_KIND_DAMAGE_AIR,
        *FIGHTER_STATUS_KIND_DOWN, *FIGHTER_STATUS_KIND_DOWN_WAIT, *FIGHTER_STATUS_KIND_DOWN_WAIT_CONTINUE,
        *FIGHTER_STATUS_KIND_DOWN_DAMAGE, *FIGHTER_STATUS_KIND_DOWN_REFLECT_LR,
    ];
    if !inert.contains(&status) {
        if StatusModule::situation_kind(boma) == *SITUATION_KIND_GROUND {
            StatusModule::change_status_force(boma, *FIGHTER_STATUS_KIND_DOWN_WAIT, false);
        } else {
            StatusModule::change_status_force(boma, *FIGHTER_STATUS_KIND_DAMAGE_FALL, false);
        }
    }
    // pas de commande pendant ce temps
    ControlModule::clear_command(boma, true);
}

// ------------------------------------------------------------------ chaque image, pour chaque perso

// ------------------------------------------------------------------ COUNTER (parry)

#[derive(Clone, Copy)]
struct CounterFx {
    t: i32,
    main: u32,
    swoosh: u32,
    sparks: [u32; 4],
}
const CINIT: CounterFx = CounterFx { t: -1, main: NONE, swoosh: NONE, sparks: [NONE; 4] };
static mut CFX: [CounterFx; 8] = [CINIT; 8];
static mut PARRY_PREV: [bool; 8] = [false; 8];
static mut SE_T: [i32; 8] = [-1; 8];
static mut CONTRE_PREV: [bool; 8] = [false; 8];
/// paralysie demandée (images) / restante / effet électrique, par joueur
static mut PARA_REQ: [i32; 8] = [0; 8];
/// coup paralysant actif (images restantes avant de l'effacer)
static mut PARA_ATK: [i32; 8] = [0; 8];
static mut BOMA_OF: [usize; 8] = [0; 8];
/// zoom de parry en cours (images restantes)
static mut ZOOM_T: [i32; 8] = [0; 8];
static mut PARA_T: [i32; 8] = [0; 8];
static mut PARA_H: [u32; 8] = [0; 8];

/// au parry : paralyse l'adversaire le plus proche (celui qui a frappé le bouclier)
unsafe fn parry_paralyze(boma: *mut BattleObjectModuleAccessor, me: usize, frames: i32) {
    if frames <= 0 {
        return;
    }
    let p = *PostureModule::pos(boma);
    let mut best: Option<(usize, f32)> = None;
    for i in 0..8usize {
        if i == me {
            continue;
        }
        let id = Fighter::get_id_from_entry_id(i as i32);
        if id == 0 || id == 0x50000000 || !sv_battle_object::is_active(id) {
            continue;
        }
        let o = sv_battle_object::module_accessor(id);
        if o.is_null() {
            continue;
        }
        let q = *PostureModule::pos(o);
        let d = ((q.x - p.x).powi(2) + (q.y - p.y).powi(2)).sqrt();
        if d < 80.0 && best.map_or(true, |(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    if let Some((i, _)) = best {
        PARA_REQ[i] = frames;
        log(&format!("paralysie : joueur {} pendant {} images", i + 1, frames));
    }
}

/// à chaque image du perso paralysé : gel + éclairs, puis nettoyage
unsafe fn paralysis_frame(boma: *mut BattleObjectModuleAccessor, me: usize) {
    if PARA_REQ[me] > 0 {
        let n = PARA_REQ[me];
        PARA_REQ[me] = 0;
        StopModule::set_hit_stop_frame(boma, n, false);
        let zero = Vector3f { x: 0.0, y: 0.0, z: 0.0 };
        if PARA_H[me] != 0 && EffectModule::is_exist_effect(boma, PARA_H[me]) {
            EffectModule::kill(boma, PARA_H[me], true, true);
        }
        PARA_H[me] = EffectModule::req_follow(boma, Hash40::new("sys_damage_paralysis"), Hash40::new("hip"), &zero, &zero, 1.2, true, 0, 0, 0, 0, 0, false, false) as u32;
        SoundModule::play_se(boma, Hash40::new("se_common_electric_hit_m"), true, false, false, false, enSEType(0));
        PARA_T[me] = n;
        return;
    }
    if PARA_T[me] > 0 {
        PARA_T[me] -= 1;
        if PARA_T[me] == 0 && PARA_H[me] != 0 {
            if EffectModule::is_exist_effect(boma, PARA_H[me]) {
                EffectModule::kill(boma, PARA_H[me], true, true);
            }
            PARA_H[me] = 0;
        }
    }
}
/// adversaire touché par le coup du contre (id d'objet, 0 = rien) → zoom critique à la prochaine image
static mut CRIT_REQ: [u32; 8] = [0; 8];
static mut CRIT_DONE: [bool; 8] = [false; 8];

/// le perso est-il dans l'état « contre déclenché » ?
unsafe fn in_contre(boma: *mut BattleObjectModuleAccessor) -> bool {
    let kind = utility::get_kind(&mut *boma);
    let st = StatusModule::status_kind(boma);
    let pairs: [(i32, i32); 16] = [
        (*FIGHTER_KIND_IKE, *FIGHTER_IKE_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_MARTH, *FIGHTER_MARTH_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_LUCINA, *FIGHTER_MARTH_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_ROY, *FIGHTER_ROY_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_CHROM, *FIGHTER_ROY_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_LITTLEMAC, *FIGHTER_LITTLEMAC_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_GEKKOUGA, *FIGHTER_GEKKOUGA_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_SHULK, *FIGHTER_SHULK_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_KAMUI, *FIGHTER_KAMUI_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_PEACH, *FIGHTER_PEACH_STATUS_KIND_SPECIAL_N_HIT),
        (*FIGHTER_KIND_DAISY, *FIGHTER_PEACH_STATUS_KIND_SPECIAL_N_HIT),
        (*FIGHTER_KIND_LUCARIO, *FIGHTER_LUCARIO_STATUS_KIND_SPECIAL_LW_SPLIT),
        (*FIGHTER_KIND_GAOGAEN, *FIGHTER_GAOGAEN_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_EDGE, *FIGHTER_EDGE_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_KROOL, *FIGHTER_KROOL_STATUS_KIND_SPECIAL_LW_HIT),
        (*FIGHTER_KIND_PALUTENA, *FIGHTER_PALUTENA_STATUS_KIND_SPECIAL_LW_REFLECT),
    ];
    pairs.iter().any(|(k, s2)| *k == kind && *s2 == st)
}

/// portrait de Final Smash du jeu (chara_6 du perso et de son costume, skins modés compris)
unsafe fn start_cutin(fighter: &mut L2CFighterCommon, boma: *mut BattleObjectModuleAccessor) {
    fighter.clear_lua_stack();
    smash::app::sv_animcmd::FT_START_CUTIN(fighter.lua_state_agent);
    fighter.clear_lua_stack();
    if !SE_CUTIN.is_empty() {
        SoundModule::play_se(boma, Hash40::new(&SE_CUTIN), true, false, false, false, enSEType(0));
    }
}

unsafe fn play_stun_se(boma: *mut BattleObjectModuleAccessor, me: usize) {
    if SE_NAME.is_empty() {
        return;
    }
    for n in SE_NAME.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()) {
        SoundModule::play_se(boma, Hash40::new(n), true, false, false, false, enSEType(0));
    }
    SE_T[me] = 0;
}

unsafe fn stun_se_frame(boma: *mut BattleObjectModuleAccessor, me: usize) {
    if SE_T[me] < 0 {
        return;
    }
    SE_T[me] += 1;
    if SE_T[me] >= SE_LEN {
        for n in SE_NAME.split(',').map(|x| x.trim()).filter(|x| !x.is_empty()) {
            SoundModule::stop_se(boma, Hash40::new(n), 0);
        }
        SE_T[me] = -1;
    }
}
static mut CTEST_T: i32 = 0;
const C_END: i32 = 92;

unsafe fn counter_kill(boma: *mut BattleObjectModuleAccessor, f: &mut CounterFx) {
    kill(boma, &mut f.main);
    kill(boma, &mut f.swoosh);
    for h in f.sparks.iter_mut() {
        kill(boma, h);
    }
    f.t = -1;
}

fn lerp3(a: (f32, f32, f32), b: (f32, f32, f32), k: f32) -> (f32, f32, f32) {
    let k = k.clamp(0.0, 1.0);
    (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k)
}

unsafe fn counter_start(boma: *mut BattleObjectModuleAccessor, me: usize, c: &Cfg) {
    let f = &mut CFX[me];
    counter_kill(boma, f);
    f.t = 0;
    // éclair blanc sur le perso
    let p = *PostureModule::pos(boma);
    let pos = Vector3f { x: p.x, y: p.y + 10.0, z: p.z + 2.0 };
    let zero = Vector3f { x: 0.0, y: 0.0, z: 0.0 };
    EffectModule::req(boma, Hash40::new("sys_smash_flash"), &pos, &zero, 2.2, 0, -1, false, 0);
    if c.counter_sound {
        play_stun_se(boma, me);
    }
    if c.parry_quake {
        CameraModule::req_quake(boma, *CAMERA_QUAKE_KIND_M);
    }
    log(&format!("COUNTER : joueur {} ({}) a fait un parry", me + 1, kind_name(utility::get_kind(&mut *boma))));
}

unsafe fn counter_frame(boma: *mut BattleObjectModuleAccessor, me: usize, c: &Cfg) {
    let f = &mut CFX[me];
    if f.t < 0 {
        return;
    }
    let t = f.t;
    f.t += 1;
    let dur = c.counter_duree.max(20);
    if t >= dur {
        counter_kill(boma, f);
        return;
    }
    let cam = hud_cam();
    let ch = cam[2] - cam[3];
    if !(ch > 1.0) {
        return;
    }
    let left = match c.side {
        1 => true,
        2 => false,
        _ => me % 2 == 0,
    };
    let mut cx = if left { c.counter_x } else { 1.0 - c.counter_x };
    let cy = c.counter_y;
    // 1) arrive en grossissant (6 images), 2) doré, 3) orange, 4) rouge, 5) se brouille et disparaît
    let tf = t as f32;
    // l'arrivée garde sa vitesse ; le reste de l'animation (doré → orange → rouge → brouillé) s'étire sur counter_duree
    let uf = if t < 6 { tf } else { 6.0 + (tf - 6.0) * (C_END - 6) as f32 / (dur - 6) as f32 };
    let u = uf as i32;
    let scale = if t < 6 { 1.45 - 0.45 * (1.0 - (1.0 - tf / 6.0).powi(2)) } else { 1.0 };
    let gold = (1.0, 1.0, 1.0);
    let orange = (1.0, 0.82, 0.62);
    let red = (1.0, 0.42, 0.34);
    let dark = (0.8, 0.2, 0.18);
    let rgb = if u < 40 { gold } else if u < 60 { lerp3(gold, orange, (uf - 40.0) / 20.0) } else if u < 78 { lerp3(orange, red, (uf - 60.0) / 18.0) } else { lerp3(red, dark, (uf - 78.0) / 6.0) };
    let mut alpha = if t < 6 { 0.75 + 0.25 * tf / 6.0 } else { 1.0 };
    if u >= 78 {
        alpha = (1.0 - (uf - 78.0) / (C_END - 78) as f32).max(0.0);
        // brouillage : petits sauts gauche / droite
        cx += if t % 2 == 0 { 0.006 } else { -0.006 };
    }
    let hh = c.counter_size * ch * scale;
    let ww = hh * 4.0;
    place(boma, &mut f.main, "sys_combohud_counter", cam, c, cx, cy, ww, hh, alpha);
    fx_rgb(boma, f.main, rgb);
    // traînée de feu derrière, au début
    if t < 15 {
        let a = 1.0 - tf / 15.0;
        let sx = if left { cx + 0.05 } else { cx - 0.05 };
        place(boma, &mut f.swoosh, "sys_combohud_swoosh", cam, c, sx, cy + 0.005, ww * 1.2, hh * 0.8, a);
    } else {
        kill(boma, &mut f.swoosh);
    }
    // étincelles qui scintillent
    let offs = [(-0.085, -0.045, 0.30), (0.072, -0.05, 0.24), (0.095, 0.03, 0.18), (-0.035, 0.045, 0.15)];
    for (k, (dx, dy, sz)) in offs.iter().enumerate() {
        let start = 6 + 3 * k as i32;
        let stop = 70 - 8 * k as i32;
        if u >= start && u < stop {
            let tw = 0.55 + 0.45 * ((tf * 0.45 + k as f32 * 1.7).sin());
            let ss = sz * hh * (0.8 + 0.4 * tw);
            let dxs = if left { *dx } else { -*dx };
            place(boma, &mut f.sparks[k], "sys_combohud_spark", cam, c, cx + dxs, cy + dy, ss, ss, tw * alpha);
            fx_rgb(boma, f.sparks[k], rgb);
        } else {
            kill(boma, &mut f.sparks[k]);
        }
    }
}

// ------------------------------------------------------------------ DANGER (paliers) et STUN! (15 coups)

#[derive(Clone, Copy)]
struct BannerFx {
    start: bool,
    t: i32,
    main: u32,
    swoosh: u32,
    sparks: [u32; 4],
    victim: u32,
    stars: u32,
}
const BINIT: BannerFx = BannerFx { start: false, t: -1, main: NONE, swoosh: NONE, sparks: [NONE; 4], victim: 0, stars: 0 };
static mut DFX: [BannerFx; 8] = [BINIT; 8];
static mut SFX: [BannerFx; 8] = [BINIT; 8];
/// FOCUS (effondrement au parry) : bandeau du côté de l'adversaire + fond sombre / traits sur lui
static mut FFX: [BannerFx; 8] = [BINIT; 8];
static mut FOCUS_LEFT: [bool; 8] = [false; 8];
static mut FOCUS_TGT: [u32; 8] = [0; 8];
static mut FOCUS_BG: [u32; 8] = [0; 8];
static mut FOCUS_LN: [u32; 8] = [0; 8];
/// zoom FOCUS en cours (à défaire à la fin, même si le bandeau est déjà effacé)
static mut FOCUS_ZOOM: [bool; 8] = [false; 8];

unsafe fn banner_kill(boma: *mut BattleObjectModuleAccessor, f: &mut BannerFx) {
    kill(boma, &mut f.main);
    kill(boma, &mut f.swoosh);
    for h in f.sparks.iter_mut() {
        kill(boma, h);
    }
    if f.stars != 0 && f.victim != 0 && sv_battle_object::is_active(f.victim) {
        let vb = sv_battle_object::module_accessor(f.victim);
        if !vb.is_null() && EffectModule::is_exist_effect(vb, f.stars) {
            EffectModule::kill(vb, f.stars, true, true);
        }
    }
    f.stars = 0;
    f.victim = 0;
    f.t = -1;
    f.start = false;
}

/// DANGER : arrive de la droite, s'arrête au milieu (doré → orange → rouge), repart à gauche
unsafe fn danger_frame(boma: *mut BattleObjectModuleAccessor, me: usize, c: &Cfg) {
    let f = &mut DFX[me];
    if f.start {
        banner_kill(boma, f);
        f.t = 0;
    }
    if f.t < 0 {
        return;
    }
    const IN: i32 = 8;
    const HOLD: i32 = 52;
    const OUT: i32 = 9;
    let t = f.t;
    f.t += 1;
    if t >= IN + HOLD + OUT {
        banner_kill(boma, f);
        return;
    }
    let cam = hud_cam();
    let ch = cam[2] - cam[3];
    let cw = cam[1] - cam[0];
    if !(ch > 1.0 && cw > 1.0) {
        return;
    }
    let tf = t as f32;
    let x = if t < IN {
        let k = 1.0 - (1.0 - tf / IN as f32).powi(3);
        0.5 + 0.8 * (1.0 - k)
    } else if t < IN + HOLD {
        0.5 - (tf - IN as f32) * 0.0003
    } else {
        let k = ((tf - (IN + HOLD) as f32) / OUT as f32).powi(2);
        0.5 - HOLD as f32 * 0.0003 - 0.9 * k
    };
    let u = tf - IN as f32;
    let gold = (1.0, 1.0, 1.0);
    let orange = (1.0, 0.82, 0.62);
    let red = (1.0, 0.42, 0.34);
    let dark = (0.8, 0.2, 0.18);
    let rgb = if u < 16.0 { gold } else if u < 30.0 { lerp3(gold, orange, (u - 16.0) / 14.0) } else if u < 44.0 { lerp3(orange, red, (u - 30.0) / 14.0) } else { lerp3(red, dark, (u - 44.0) / 8.0) };
    let hh = c.danger_size * ch;
    let ww = hh * 4.0;
    let y = c.danger_y;
    place(boma, &mut f.main, "sys_combohud_danger", cam, c, x, y, ww, hh, 1.0);
    fx_rgb(boma, f.main, rgb);
    // traînée pendant l'entrée et la sortie
    let wf = ww / cw;
    if t < IN || t >= IN + HOLD {
        let off = if t < IN { wf * 0.45 } else { -wf * 0.45 };
        place(boma, &mut f.swoosh, "sys_combohud_swoosh", cam, c, x + off, y, ww * 1.1, hh * 0.7, 1.0);
    } else {
        kill(boma, &mut f.swoosh);
    }
    // étincelles pendant l'arrêt
    let offs = [(-0.33, -0.09, 0.22), (0.30, -0.10, 0.18), (0.36, 0.07, 0.14), (-0.12, 0.10, 0.11)];
    for (k, (dx, dy, sz)) in offs.iter().enumerate() {
        if t >= IN && t < IN + HOLD - 6 {
            let tw = 0.55 + 0.45 * (tf * 0.45 + k as f32 * 1.7).sin();
            let ss = sz * ww * (0.8 + 0.4 * tw);
            place(boma, &mut f.sparks[k], "sys_combohud_spark", cam, c, x + dx * wf, y + dy * ww / ch, ss, ss, tw);
            fx_rgb(boma, f.sparks[k], rgb);
        } else {
            kill(boma, &mut f.sparks[k]);
        }
    }
}

/// STUN! sous le compteur + étoiles d'étourdissement sur l'adversaire
unsafe fn stun_frame(boma: *mut BattleObjectModuleAccessor, me: usize, c: &Cfg) {
    // « ADVANTAGE!! » en italique violet, sous le COUNTER du joueur (même animation que le COUNTER)
    let f = &mut SFX[me];
    if f.start {
        banner_kill(boma, f);
        f.t = 0;
    }
    if f.t < 0 {
        return;
    }
    // adv_duree : temps d'affichage d'ADVANTAGE!! (0 = même durée que le COUNTER)
    let end = (if c.adv_duree > 0 { c.adv_duree } else { c.counter_duree }).max(20);
    let t = f.t;
    f.t += 1;
    if t >= end {
        banner_kill(boma, f);
        return;
    }
    let cam = hud_cam();
    let ch = cam[2] - cam[3];
    if !(ch > 1.0) {
        return;
    }
    let left = match c.side {
        1 => true,
        2 => false,
        _ => me % 2 == 0,
    };
    let tf = t as f32;
    let fade0 = end - 14;
    let scale = if t < 6 { 1.45 - 0.45 * (1.0 - (1.0 - tf / 6.0).powi(2)) } else { 1.0 };
    let mut alpha = if t < 6 { 0.75 + 0.25 * tf / 6.0 } else { 1.0 };
    let mut x = if left { c.counter_x } else { 1.0 - c.counter_x };
    if t >= fade0 {
        alpha = (1.0 - (tf - fade0 as f32) / 14.0).max(0.0);
        x += if t % 2 == 0 { 0.005 } else { -0.005 };
    }
    let y = c.counter_y + c.adv_dy;
    let hh = c.adv_size * ch * scale;
    let ww = hh * 5.333;
    place(boma, &mut f.main, "sys_combohud_adv", cam, c, x, y, ww, hh, alpha);
}

/// Au parry : l'adversaire le plus proche reçoit un coup « effondrement » (attribut de l'Attaque Focus
/// de Ryu/Ken), porté directement sur lui comme une chope, donc même s'il est loin.
unsafe fn crumple_nearest(fighter: &mut L2CFighterCommon, boma: *mut BattleObjectModuleAccessor, me: usize, dmg: f32) -> u32 {
    let mx = PostureModule::pos_x(boma);
    let my = PostureModule::pos_y(boma);
    let mut best: Option<(f32, u32)> = None;
    for k in 0..8 {
        if k == me || BOMA_OF[k] == 0 {
            continue;
        }
        let ob = BOMA_OF[k] as *mut BattleObjectModuleAccessor;
        let id = (*ob).battle_object_id;
        if !sv_battle_object::is_active(id) || utility::get_category(&mut *ob) != *BATTLE_OBJECT_CATEGORY_FIGHTER {
            continue;
        }
        let st = StatusModule::status_kind(ob);
        if [*FIGHTER_STATUS_KIND_DEAD, *FIGHTER_STATUS_KIND_REBIRTH, *FIGHTER_STATUS_KIND_STANDBY, *FIGHTER_STATUS_KIND_ENTRY].contains(&st) {
            continue;
        }
        let (x, y) = (PostureModule::pos_x(ob), PostureModule::pos_y(ob));
        let d = (x - mx) * (x - mx) + (y - my) * (y - my);
        if best.map_or(true, |b| d < b.0) {
            best = Some((d, id));
        }
    }
    let Some((_, tid)) = best else { return 0 };
    let tb = sv_battle_object::module_accessor(tid);
    if tb.is_null() {
        return 0;
    }
    // l'état « effondrement » du jeu (celui de l'Attaque Focus de Ryu), au sol ou en l'air
    DamageModule::add_damage(tb, dmg, 0);
    let air = StatusModule::situation_kind(tb) == *SITUATION_KIND_AIR;
    let st = if air { *FIGHTER_STATUS_KIND_SAVING_DAMAGE_AIR } else { *FIGHTER_STATUS_KIND_SAVING_DAMAGE };
    StatusModule::change_status_request_from_script(tb, st, true);
    log(&format!("parry : effondrement de l'adversaire {:x} ({})", tid, if air { "en l'air" } else { "au sol" }));
    tid
}

/// FOCUS : arrêt sur image, écran assombri, traits, zoom sur l'adversaire, son, texte violet de son côté
unsafe fn focus_start(boma: *mut BattleObjectModuleAccessor, me: usize, tid: u32, c: &Cfg) {
    let tb = sv_battle_object::module_accessor(tid);
    if tb.is_null() {
        return;
    }
    focus_end(me);
    let te = WorkModule::get_int(tb, *FIGHTER_INSTANCE_WORK_ID_INT_ENTRY_ID).clamp(0, 7) as usize;
    FOCUS_LEFT[me] = match c.side { 1 => true, 2 => false, _ => te % 2 == 0 };
    FOCUS_TGT[me] = tid;
    FFX[me].start = true;
    let zero = Vector3f { x: 0.0, y: 0.0, z: 0.0 };
    if c.focus_sombre > 0.0 {
        let h = EffectModule::req_on_joint(tb, Hash40::new("sys_bg_black"), Hash40::new("top"), &zero, &zero, 1.0, &zero, &zero, true, 0, 0, 0) as u32;
        if h != 0 {
            EffectModule::set_alpha(tb, h, c.focus_sombre);
            FOCUS_BG[me] = h;
        }
    }
    if c.focus_traits {
        // traits du fond « coup final » du jeu, passés en blanc
        let h = EffectModule::req_on_joint(tb, Hash40::new("sys_bg_finishhit"), Hash40::new("top"), &zero, &zero, 1.0, &zero, &zero, true, 0, 0, 0) as u32;
        if h != 0 {
            EffectModule::set_rgb(tb, h, 2.0, 1.55, 1.1);
            EffectModule::set_alpha(tb, h, 0.8);
            FOCUS_LN[me] = h;
        }
    }
    if c.focus_gel > 0 {
        StopModule::set_hit_stop_frame(tb, c.focus_gel, false);
        StopModule::set_hit_stop_frame(boma, c.focus_gel, false);
    }
    if c.focus_zoom > 0.0 {
        CameraModule::zoom_in(tb, 3, 0, c.focus_zoom, &smash::phx::Vector2f { x: 0.0, y: 0.0 }, true);
        FOCUS_ZOOM[me] = true;
    }
    if !SE_FOCUS.is_empty() {
        SoundModule::play_se(boma, Hash40::new(&SE_FOCUS), true, false, false, false, enSEType(0));
    }
}

unsafe fn focus_end(me: usize) {
    let tid = FOCUS_TGT[me];
    let mut zoom_done = false;
    if tid != 0 && sv_battle_object::is_active(tid) {
        let tb = sv_battle_object::module_accessor(tid);
        if !tb.is_null() {
            for h in [FOCUS_BG[me], FOCUS_LN[me]] {
                if h != 0 && EffectModule::is_exist_effect(tb, h) {
                    EffectModule::kill(tb, h, true, true);
                }
            }
            // bug corrigé : avant, le bandeau était effacé AVANT ce test (t = -1) et le zoom ne se défaisait jamais
            if FOCUS_ZOOM[me] {
                CameraModule::zoom_out(tb, 6);
                zoom_done = true;
            }
        }
    }
    // l'adversaire a disparu (KO…) : on défait le zoom avec le joueur qui a fait le parry
    if FOCUS_ZOOM[me] && !zoom_done {
        let b = BOMA_OF[me] as *mut BattleObjectModuleAccessor;
        if !b.is_null() {
            CameraModule::zoom_out(b, 6);
        }
    }
    FOCUS_ZOOM[me] = false;
    FOCUS_BG[me] = 0;
    FOCUS_LN[me] = 0;
    FOCUS_TGT[me] = 0;
}

unsafe fn focus_frame(boma: *mut BattleObjectModuleAccessor, me: usize, c: &Cfg) {
    let f = &mut FFX[me];
    if f.start {
        banner_kill(boma, f);
        f.t = 0;
    }
    if f.t < 0 {
        return;
    }
    let end = c.focus_duree.max(20);
    let t = f.t;
    f.t += 1;
    if t >= end {
        banner_kill(boma, &mut FFX[me]);
        focus_end(me);
        return;
    }
    let cam = hud_cam();
    let ch = cam[2] - cam[3];
    if !(ch > 1.0) {
        return;
    }
    let left = FOCUS_LEFT[me];
    let tf = t as f32;
    let fade0 = end - 12;
    let scale = if t < 6 { 1.5 - 0.5 * (1.0 - (1.0 - tf / 6.0).powi(2)) } else { 1.0 };
    let mut alpha = if t < 6 { 0.75 + 0.25 * tf / 6.0 } else { 1.0 };
    let x = if left { c.counter_x } else { 1.0 - c.counter_x };
    if t >= fade0 {
        alpha = (1.0 - (tf - fade0 as f32) / 12.0).max(0.0);
    }
    let hh = c.focus_size * ch * scale;
    let ww = hh * 5.333;
    place(boma, &mut f.main, "sys_combohud_focus", cam, c, x, c.focus_y, ww, hh, alpha);
}

unsafe extern "C" fn fighter_frame(fighter: &mut L2CFighterCommon) {
    let boma = fighter.module_accessor;
    let me = entry(boma);
    vie_frame(boma, me);
    ko_frame(boma, me);
    let s = &mut ST[me];
    s.tick = s.tick.wrapping_add(1);
    let status = StatusModule::status_kind(boma);
    if !SEEN[me] {
        SEEN[me] = true;
        log(&format!("perso vu : joueur {} = {} (ready_go={})", me + 1, kind_name(utility::get_kind(&mut *boma)), sv_information::is_ready_go()));
    }
    let dead = [*FIGHTER_STATUS_KIND_DEAD, *FIGHTER_STATUS_KIND_REBIRTH, *FIGHTER_STATUS_KIND_ENTRY, *FIGHTER_STATUS_KIND_STANDBY,
                *FIGHTER_STATUS_KIND_WIN, *FIGHTER_STATUS_KIND_LOSE].contains(&status);
    // relit config.txt une fois au début de chaque match (avant le « GO »)
    if !sv_information::is_ready_go() {
        if !CFG_RELOADED {
            CFG_RELOADED = true;
            load_cfg();
            // nouveau match : plus aucune image du HUD de l'ancien
            SPR = [SPR0; SPR_N];
        }
    } else {
        CFG_RELOADED = false;
    }
    if dead || !sv_information::is_ready_go() {
        counter_kill(boma, &mut CFX[me]);
        banner_kill(boma, &mut DFX[me]);
        banner_kill(boma, &mut SFX[me]);
        if FFX[me].t >= 0 { banner_kill(boma, &mut FFX[me]); focus_end(me); }
        PARRY_PREV[me] = false;
        PARA_REQ[me] = 0;
        if PARA_T[me] > 0 && PARA_H[me] != 0 && EffectModule::is_exist_effect(boma, PARA_H[me]) {
            EffectModule::kill(boma, PARA_H[me], true, true);
        }
        PARA_T[me] = 0;
        PARA_H[me] = 0;
        if ZOOM_T[me] > 0 {
            ZOOM_T[me] = 0;
            CameraModule::zoom_out(boma, 1);
        }
        hide_all(boma, s);
        let t = s.tick;
        *s = INIT;
        s.tick = t;
        return;
    }
    BOMA_OF[me] = boma as usize;
    let c = CFG;
    paralysis_frame(boma, me);
    if PARA_ATK[me] > 0 {
        PARA_ATK[me] -= 1;
        if PARA_ATK[me] == 0 {
            AttackModule::clear(boma, 7, false);
        }
    }
    if ZOOM_T[me] > 0 {
        ZOOM_T[me] -= 1;
        if ZOOM_T[me] == 0 {
            CameraModule::zoom_out(boma, 6);
        }
    }
    // spike : la victime part en « éjection météore » → son DANGER pour celui qui l'a frappée
    let meteor = status == *FIGHTER_STATUS_KIND_DAMAGE_FLY_METEOR;
    if meteor && !METEOR_PREV[me] && c.danger_spike {
        let a = LAST_ATTACKER[me];
        if a >= 0 && (a as usize) < 8 && a as usize != me {
            ST[a as usize].danger = true;
        }
    }
    METEOR_PREV[me] = meteor;
    stun_se_frame(boma, me);
    if s.danger {
        s.danger = false;
        if !SE_DANGER.is_empty() {
            SoundModule::play_se(boma, Hash40::new(&SE_DANGER), true, false, false, false, enSEType(0));
        }
    }
    if s.fx > 0 {
        let k = (s.fx - 1) as usize;
        s.fx = 0;
        if let Some(n) = COMBO_FX.get(k) {
            // comme l'effet de combo Mario & Luigi : sur la tête de celui qui frappe
            let zero = Vector3f { x: 0.0, y: 0.0, z: 0.0 };
            EffectModule::req_on_joint(boma, Hash40::new(n), Hash40::new("head"), &zero, &zero, 1.0, &zero, &zero, false, 0, 0, 0);
        }
    }
    if s.cutin {
        s.cutin = false;
        // portrait de Final Smash du jeu : chara_6 du perso et de son costume (skins modés compris)
        start_cutin(fighter, boma);
        log(&format!("portrait de Final Smash : joueur {}", me + 1));
    }
    if s.quake_t >= 0 {
        if s.quake_t == 0 || s.quake_t == 18 {
            CameraModule::req_quake(boma, *CAMERA_QUAKE_KIND_L);
        }
        s.quake_t += 1;
        if s.quake_t > 18 {
            s.quake_t = -1;
        }
    }
    if s.snd {
        s.snd = false;
        play_stun_se(boma, me);
    }
    if c.effets {
        danger_frame(boma, me, &c);
        stun_frame(boma, me, &c);
        focus_frame(boma, me, &c);
    } else {
        if DFX[me].t >= 0 { banner_kill(boma, &mut DFX[me]); }
        if SFX[me].t >= 0 { banner_kill(boma, &mut SFX[me]); }
        if FFX[me].t >= 0 { banner_kill(boma, &mut FFX[me]); focus_end(me); }
    }
    if c.counter {
        let parry = status == *FIGHTER_STATUS_KIND_GUARD_DAMAGE
            && WorkModule::is_flag(boma, *FIGHTER_STATUS_GUARD_ON_WORK_FLAG_JUST_SHIELD);
        if parry && !PARRY_PREV[me] {
            counter_start(boma, me, &c);
            let mut focused = false;
            if c.parry_crumple {
                let tid = crumple_nearest(fighter, boma, me, c.parry_paralysie_degats.max(1.0));
                if tid != 0 && c.parry_focus && c.effets {
                    focus_start(boma, me, tid, &c);
                    focused = true;
                }
            } else if c.parry_paralysie > 0 && c.parry_paralysie_degats > 0.0 {
                // vraie paralysie du jeu (comme le Paralyseur de Samus sans armure) : un coup paralysant autour du perso
                macros::ATTACK(fighter, 7, 0, Hash40::new("top"), c.parry_paralysie_degats, 361, 0, 20, 0, 16.0, 0.0, 10.0, 0.0, None, None, None, 1.0, 0.0, *ATTACK_SETOFF_KIND_OFF, *ATTACK_LR_CHECK_POS, false, 0, 0.0, 0, false, false, false, false, true, *COLLISION_SITUATION_MASK_GA, *COLLISION_CATEGORY_MASK_FIGHTER, *COLLISION_PART_MASK_ALL, false, Hash40::new("collision_attr_paralyze"), *ATTACK_SOUND_LEVEL_M, *COLLISION_SOUND_ATTR_ELEC, *ATTACK_REGION_NONE);
                PARA_ATK[me] = 3;
                log(&format!("paralysie : coup paralysant du joueur {}", me + 1));
            }
            if c.parry_danger && c.effets {
                // même animation que les paliers de combo : DANGER + son + 2 tremblements
                ST[me].danger = true;
                ST[me].quake_t = 0;
                DFX[me].start = true;
            }
            if c.parry_zoom > 0.0 && !focused {
                CameraModule::zoom_in(boma, 3, 0, c.parry_zoom, &smash::phx::Vector2f { x: 0.0, y: 0.0 }, true);
                ZOOM_T[me] = c.parry_zoom_duree;
            }
        }
        PARRY_PREV[me] = parry;
        // contre déclenché (Ike, Marth, Little Mac…) : COUNTER + portrait de Final Smash
        let contre = c.contre && in_contre(boma);
        if contre && !CONTRE_PREV[me] {
            CRIT_DONE[me] = false;
            counter_start(boma, me, &c);
            if c.effets {
                start_cutin(fighter, boma);
            }
            log(&format!("contre : joueur {} ({})", me + 1, kind_name(utility::get_kind(&mut *boma))));
        }
        CONTRE_PREV[me] = contre;
        // le coup du contre a touché : zoom de coup critique (même fonction que HDR pour le side-B de Lucario)
        if CRIT_REQ[me] != 0 {
            let tid = CRIT_REQ[me];
            CRIT_REQ[me] = 0;
            if sv_battle_object::is_active(tid) {
                let tb = sv_battle_object::module_accessor(tid);
                if !tb.is_null() {
                    // zoom de la caméra sur le perso + arrêt sur image + son de coup critique
                    // (la fonction « coup critique » du jeu plantait avec les persos autres que Lucario)
                    CameraModule::zoom_in(boma, 3, 0, 1.7, &smash::phx::Vector2f { x: 0.0, y: 0.0 }, true);
                    ZOOM_T[me] = 26;
                    StopModule::set_hit_stop_frame(boma, 14, false);
                    StopModule::set_hit_stop_frame(tb, 14, false);
                    SoundModule::play_se(boma, Hash40::new("se_common_criticalhit"), true, false, false, false, enSEType(0));
                    log(&format!("zoom du contre : joueur {}", me + 1));
                }
            }
        }
        if c.counter_test && me == 0 {
            CTEST_T += 1;
            if CTEST_T % 150 == 1 {
                counter_start(boma, me, &c);
            }
        }
        counter_frame(boma, me, &c);
    } else if CFX[me].t >= 0 {
        counter_kill(boma, &mut CFX[me]);
    }
    if c.test && me == 0 {
        TEST_A.hits = 12;
        draw_at(boma, &mut TEST_A, &c, 1.0, "sys_combohud_", true);
        return;
    }
    let is_cpu = {
        let mgr = FIGHTER_MANAGER;
        if mgr.is_null() {
            false
        } else {
            let info = FighterManager::get_fighter_information(mgr, FighterEntryID(me as i32));
            !info.is_null() && FighterInformation::is_operation_cpu(info)
        }
    };
    let cpu_ok = c.cpu || !is_cpu;
    // délai pour placer le coup suivant : grace_cpu pour les ordinateurs (si réglé), sinon grace
    let grace = if is_cpu && c.grace_cpu >= 0 { c.grace_cpu } else { c.grace };
    if !allowed(boma) || !cpu_ok {
        hide_all(boma, s);
        s.hits = 0;
        s.active = false;
        return;
    }
    s.since += 1;
    // le combo tient tant que l'adversaire est étourdi / saisi / au sol, pendant le Final Smash,
    // et encore « grace » images après qu'il a récupéré
    if s.active {
        let held = s.since <= 3
            || StopModule::is_stop(boma)
            || WorkModule::is_flag(boma, *FIGHTER_INSTANCE_WORK_ID_FLAG_FINAL)
            || opponent_stunned(me);
        if held {
            s.free = 0;
        } else {
            s.free += 1;
            if s.free > grace {
                s.active = false;
                s.linger = c.linger + FADE;
            }
        }
    }
    if s.pop > 0 {
        s.pop -= 1;
    }
    let visible = s.hits >= c.min_hits && (s.active || s.linger > 0);
    if !visible {
        if s.linger > 0 {
            s.linger -= 1;
        }
        hide_all(boma, s);
        return;
    }
    let alpha = if s.active || s.linger > FADE { 1.0 } else { s.linger as f32 / FADE as f32 };
    draw(boma, me, s, &c, alpha);
    if !s.active {
        s.linger -= 1;
        if s.linger <= 0 {
            s.hits = 0;
            hide_all(boma, s);
        }
    }
}

#[skyline::main(name = "combo_hud")]
pub fn main() {
    unsafe {
        load_cfg();
        log("combo_hud démarré");
        let text_ptr = skyline::hooks::getRegionAddress(skyline::hooks::Region::Text) as *const u8;
        let text_size = (skyline::hooks::getRegionAddress(skyline::hooks::Region::Rodata) as usize) - (text_ptr as usize);
        let text = std::slice::from_raw_parts(text_ptr, text_size);
        if let Some(off) = find_subsequence(text, COLLISION_HIT_CODE) {
            COLLISION_HIT_OFFSET = off;
            log(&format!("fonction des coups trouvée : 0x{:x}", off));
        } else {
            log("fonction des coups NON trouvée, adresse par défaut 0x67a7b0");
        }
    }
    skyline::install_hooks!(notify_log_event_collision_hit, hit_absolute_hook, hit_absolute_joint_hook, set_shield_type_hook);
    skyline::nro::add_hook(nro_hook).ok();
    unsafe {
        if training_modpack_present() {
            log_vie("jauge de vie : Training Modpack présent, dessin du HUD détourné au chargement de common");
        } else {
            LAYOUT_HOOK_POSE = true;
            install_layout_hook();
        }
    }
    Agent::new("fighter").on_line(Main, fighter_frame).install();
}
