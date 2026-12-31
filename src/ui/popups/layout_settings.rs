

use crate::config::{
    AnimationSpeed, NewTabBehavior, SearchEngine, StartupBehavior, TabBarPosition,
};
use crate::theme::{themes_in_family, ThemeFamily};
use crate::ui::icons::IconId;
use crate::ui::layout::{scale_px, Rect};
use crate::ui::renderer::TextAlign;

use super::*;

pub(super) fn build_settings_drawer_regions(
    active_cat: &SettingsCategory,
    data: &PopoverData,
    width: i32,
    height: i32,
    dpi: f32,
    scroll_offset: i32,
) -> (Vec<HitRegion>, i32, Option<Rect>) {
    let s = |v: i32| scale_px(v, dpi);
    let mut regions = Vec::new();
    let hdr_h = s(SETTINGS_HDR_H_LOGICAL).min(height);
            let rail_w = s(SETTINGS_RAIL_W_LOGICAL).min(width / 2);
            let h_pad = s(16);

            let full_btn_w = s(176);
            let close_sz = s(28);
            let full_btn_x = width - s(12) - close_sz - s(8) - full_btn_w;
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(h_pad, s(8), (full_btn_x - h_pad - s(8)).max(40), hdr_h - s(16)),
                action: None,
                kind: RegionKind::StaticLabel {
                    text: "Ayarlar".to_string(),
                    font_logical: 15,
                    bold: true,
                    mono: false,
                    muted: false,
                    align: TextAlign::Left,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(full_btn_x, (hdr_h - s(26)) / 2, full_btn_w, s(26)),
                action: Some(PopupAction::Navigate(crate::config::SETTINGS_PAGE_URL.to_string())),
                kind: RegionKind::PillButton {
                    label: "Tüm Ayarları Aç (Tam Sayfa)".to_string(),
                    active: false,
                    primary: false,
                    disabled: false,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(width - s(12) - close_sz, (hdr_h - close_sz) / 2, close_sz, close_sz),
                action: Some(PopupAction::Dismiss),
                kind: RegionKind::IconButton {
                    icon: IconId::Close,
                },
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(0, hdr_h, width, 1),
                action: None,
                kind: RegionKind::Divider,
            });
            regions.push(HitRegion {
                clip: None,
                rect: Rect::new(rail_w, hdr_h + 1, 1, (height - hdr_h - 1).max(0)),
                action: None,
                kind: RegionKind::Divider,
            });

            let mut ry = hdr_h + s(12);
            let cat_w = (rail_w - s(20)).max(60);
            let cat_h = s(34);
            let cat_gap = s(5);
            for cat in SettingsCategory::ALL {
                regions.push(HitRegion {
                    clip: None,
                    rect: Rect::new(s(10), ry, cat_w, cat_h),
                    action: Some(PopupAction::SetSettingsCategory(cat)),
                    kind: RegionKind::CategoryRow {
                        icon: cat.icon(),
                        label: cat.label().to_string(),
                        active: cat == *active_cat,
                    },
                });
                ry += cat_h + cat_gap;
            }

            let pane_clip = Rect::new(
                rail_w + 1,
                hdr_h + 1,
                (width - rail_w - 1).max(1),
                (height - hdr_h - 1).max(1),
            );
            let px = pane_clip.x + s(18);
            let pw = (pane_clip.right() - s(20) - px).max(120);
            let mut y = pane_clip.y + s(16);
            let mut pane_regions: Vec<HitRegion> = Vec::new();

            let push_section = |list: &mut Vec<HitRegion>, yy: &mut i32, title: &str| {
                list.push(HitRegion {
                    clip: Some(pane_clip),
                    rect: Rect::new(px, *yy, pw, s(16)),
                    action: None,
                    kind: RegionKind::StaticLabel {
                        text: title.to_string(),
                        font_logical: 9,
                        bold: true,
                        mono: false,
                        muted: true,
                        align: TextAlign::Left,
                    },
                });
                *yy += s(20);
            };
            let push_toggle_row = |list: &mut Vec<HitRegion>,
                                   yy: &mut i32,
                                   label: &str,
                                   on: bool,
                                   action: PopupAction| {
                let row_h = s(36);
                list.push(HitRegion {
                    clip: Some(pane_clip),
                    rect: Rect::new(px, *yy, pw, row_h),
                    action: Some(action),
                    kind: RegionKind::ToggleRow {
                        label: label.to_string(),
                        on,
                    },
                });
                *yy += row_h + s(6);
            };

            match active_cat {
                SettingsCategory::General => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "Genel".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    push_section(&mut pane_regions, &mut y, "BAŞLANGIÇTA");
                    let gap = s(8);
                    let bw3 = (pw - 2 * gap) / 3;
                    for (idx, (beh, lbl)) in [
                        (StartupBehavior::RestoreSession, "Son Oturum"),
                        (StartupBehavior::OpenHomepage, "Anasayfa"),
                        (StartupBehavior::OpenNewTab, "Yeni Sekme"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw3 + gap), y, bw3, s(32)),
                            action: Some(PopupAction::SetStartupBehavior(beh)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: data.settings.startup_behavior == beh,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "ANASAYFA");
                    let hp_text = if data.settings.homepage_url.trim().is_empty() {
                        crate::config::HOME_PAGE_URL.to_string()
                    } else {
                        data.settings.homepage_url.clone()
                    };
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(34)),
                        action: None,
                        kind: RegionKind::InfoBox {
                            text: hp_text,
                            mono: true,
                        },
                    });
                    y += s(42);
                    let can_set_current = !data.current_url.trim().is_empty()
                        && (data.current_url.starts_with("http://")
                            || data.current_url.starts_with("https://")
                            || data.current_url == crate::config::HOME_PAGE_URL);
                    for (idx, (lbl, active, action, disabled)) in [
                        (
                            "Anvil Anasayfa",
                            data.settings.homepage_url == crate::config::HOME_PAGE_URL,
                            Some(PopupAction::SetHomepage(crate::config::HOME_PAGE_URL.to_string())),
                            false,
                        ),
                        (
                            "Google",
                            data.settings.homepage_url == "https://www.google.com/",
                            Some(PopupAction::SetHomepage("https://www.google.com/".to_string())),
                            false,
                        ),
                        (
                            "Mevcut Sayfayı Yap",
                            false,
                            can_set_current.then_some(PopupAction::SetHomepageToCurrent),
                            !can_set_current,
                        ),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw3 + gap), y, bw3, s(30)),
                            action,
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active,
                                primary: false,
                                disabled,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "YENİ SEKME");
                    let bw2 = (pw - gap) / 2;
                    for (idx, (beh, lbl)) in [
                        (NewTabBehavior::AnvilHome, "Anvil Anasayfa"),
                        (NewTabBehavior::SameAsHomepage, "Anasayfa"),
                        (NewTabBehavior::Google, "Google"),
                        (NewTabBehavior::Blank, "Boş Sayfa"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let col = (idx % 2) as i32;
                        let row = (idx / 2) as i32;
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + col * (bw2 + gap), y + row * s(36), bw2, s(30)),
                            action: Some(PopupAction::SetNewTabBehavior(beh)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: data.settings.new_tab_behavior == beh,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(82);

                    push_section(&mut pane_regions, &mut y, "ARAMA MOTORU");
                    let chip_gap = s(6);
                    let bw4 = (pw - 3 * chip_gap) / 4;
                    for (idx, eng) in [
                        SearchEngine::Google,
                        SearchEngine::DuckDuckGo,
                        SearchEngine::Brave,
                        SearchEngine::Bing,
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw4 + chip_gap), y, bw4, s(30)),
                            action: Some(PopupAction::SetSearchEngine(eng)),
                            kind: RegionKind::PillButton {
                                label: eng.name().to_string(),
                                active: data.settings.search_engine == eng,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "VARSAYILAN YAKINLAŞTIRMA");
                    let z_gap = s(6);
                    let zw = (pw - 5 * z_gap) / 6;
                    for (idx, pct) in [80u16, 90, 100, 110, 125, 150].into_iter().enumerate() {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (zw + z_gap), y, zw, s(30)),
                            action: Some(PopupAction::SetDefaultZoomPercent(pct)),
                            kind: RegionKind::PillButton {
                                label: format!("%{pct}"),
                                active: data.settings.default_zoom_percent == pct,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(40);
                }

                SettingsCategory::Appearance => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "Görünüm".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    let gap = s(8);
                    let tile_w = (pw - gap) / 2;
                    let tile_h = s(54);
                    for family in [ThemeFamily::SwissEditorial, ThemeFamily::SunsetGlass] {
                        push_section(
                            &mut pane_regions,
                            &mut y,
                            &family.label().to_uppercase(),
                        );
                        let fam_themes = themes_in_family(family);
                        for (idx, theme_tok) in fam_themes.iter().enumerate() {
                            let col = (idx % 2) as i32;
                            let row = (idx / 2) as i32;
                            pane_regions.push(HitRegion {
                                clip: Some(pane_clip),
                                rect: Rect::new(
                                    px + col * (tile_w + gap),
                                    y + row * (tile_h + gap),
                                    tile_w,
                                    tile_h,
                                ),
                                action: Some(PopupAction::SelectTheme(theme_tok.id)),
                                kind: RegionKind::ThemeTile {
                                    theme_id: theme_tok.id,
                                    label: theme_tok.name,
                                    selected: theme_tok.id == data.settings.theme,
                                },
                            });
                        }
                        let theme_rows = fam_themes.len().div_ceil(2) as i32;
                        y += theme_rows * (tile_h + gap) + s(10);
                    }

                    push_section(&mut pane_regions, &mut y, "SEKME KONUMU");
                    let bw2 = (pw - gap) / 2;
                    for (idx, (pos, lbl)) in [
                        (TabBarPosition::Left, "Sol Kenar"),
                        (TabBarPosition::Top, "Üst (Klasik)"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw2 + gap), y, bw2, s(32)),
                            action: Some(PopupAction::SetTabBarPosition(pos)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: data.settings.tab_bar_position == pos,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "SOL KENAR MODU");
                    let is_expanded = data.settings.sidebar_expanded;
                    for (idx, (expanded, lbl)) in [(false, "İkon Rayı"), (true, "Geniş")]
                        .into_iter()
                        .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw2 + gap), y, bw2, s(32)),
                            action: Some(PopupAction::SetSidebarExpanded(expanded)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: is_expanded == expanded,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "ANİMASYON HIZI");
                    let spd_gap = s(5);
                    let bw5 = (pw - 4 * spd_gap) / 5;
                    for (idx, speed) in AnimationSpeed::ALL.into_iter().enumerate() {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw5 + spd_gap), y, bw5, s(30)),
                            action: Some(PopupAction::SetAnimationSpeed(speed)),
                            kind: RegionKind::PillButton {
                                label: speed.label_tr().to_string(),
                                active: data.settings.animation_speed == speed,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(44);

                    push_section(&mut pane_regions, &mut y, "ARAYÜZ ÖĞELERİ");
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Anasayfa Düğmesi",
                        data.settings.show_home_button,
                        PopupAction::ToggleShowHomeButton,
                    );
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Yer İmleri Çubuğu",
                        data.settings.show_bookmarks_bar,
                        PopupAction::ToggleShowBookmarksBar,
                    );
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "RAM Göstergesi",
                        data.settings.show_ram_pill,
                        PopupAction::ToggleShowRamPill,
                    );
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Çalışma Alanları",
                        data.settings.show_workspaces,
                        PopupAction::ToggleShowWorkspaces,
                    );
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Sekme Hover Önizleme",
                        data.settings.hover_preview_enabled,
                        PopupAction::ToggleHoverPreview,
                    );
                }

                SettingsCategory::Passwords => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "Şifreler ve Otomatik Doldurma".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(36)),
                        action: (!data.is_private).then_some(PopupAction::ImportChromeAll),
                        kind: RegionKind::PillButton {
                            label: "Chrome'dan Hepsini Aktar".to_string(),
                            active: false,
                            primary: !data.is_private,
                            disabled: data.is_private,
                        },
                    });
                    y += s(42);
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(36)),
                        action: (!data.is_private).then_some(PopupAction::ImportPasswordsCsv),
                        kind: RegionKind::PillButton {
                            label: "Google / Chrome CSV İçe Aktar".to_string(),
                            active: false,
                            primary: false,
                            disabled: data.is_private,
                        },
                    });
                    y += s(42);
                    if let Some(ref status) = data.password_import_status {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(20)),
                            action: None,
                            kind: RegionKind::StaticLabel {
                                text: status.clone(),
                                font_logical: 10,
                                bold: false,
                                mono: false,
                                muted: true,
                                align: TextAlign::Left,
                            },
                        });
                        y += s(26);
                    }

                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Otomatik Şifre Kaydetme (WebView2)",
                        data.settings.password_autosave_enabled,
                        PopupAction::TogglePasswordAutosave,
                    );
                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Genel Form Otomatik Doldurma",
                        data.settings.general_autofill_enabled,
                        PopupAction::ToggleGeneralAutofill,
                    );
                    y += s(8);

                    let can_clear = !data.is_private && data.saved_password_count > 0;
                    let clear_armed = can_clear && data.confirm_clear_passwords;
                    let clear_w = if clear_armed { s(176) } else { s(128) };
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw - clear_w - s(8), s(26)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: format!("KAYITLI ŞİFRE KASASI ({})", data.saved_password_count),
                            font_logical: 9,
                            bold: true,
                            mono: false,
                            muted: true,
                            align: TextAlign::Left,
                        },
                    });
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px + pw - clear_w, y, clear_w, s(26)),
                        action: can_clear.then_some(PopupAction::ClearAllPasswords),
                        kind: RegionKind::PillButton {
                            label: if clear_armed {
                                "Emin misiniz? Tekrar Tıkla".to_string()
                            } else {
                                "Tüm Şifreleri Sil".to_string()
                            },
                            active: clear_armed,
                            primary: clear_armed,
                            disabled: !can_clear,
                        },
                    });
                    y += s(34);

                    if data.is_private {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(32)),
                            action: None,
                            kind: RegionKind::InfoBox {
                                text: "Gizli pencerede şifre kasası kullanılamaz.".to_string(),
                                mono: false,
                            },
                        });
                        y += s(40);
                    } else if data.saved_passwords.is_empty() {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(36)),
                            action: None,
                            kind: RegionKind::InfoBox {
                                text: "Henüz kayıtlı şifre yok. CSV dosyası ile içe aktarabilirsiniz.".to_string(),
                                mono: false,
                            },
                        });
                        y += s(44);
                    } else {
                        let row_h = s(46);
                        let del_sz = s(28);
                        for entry in data.saved_passwords.iter().take(MAX_SAVED_PASSWORD_ROWS) {
                            let site_label = if entry.site_name.trim().is_empty() {
                                entry.host.clone()
                            } else {
                                format!("{} ({})", entry.site_name, entry.host)
                            };
                            let user_label = if entry.username.trim().is_empty() {
                                "(Kullanıcı adı yok)".to_string()
                            } else {
                                entry.username.clone()
                            };
                            pane_regions.push(HitRegion {
                                clip: Some(pane_clip),
                                rect: Rect::new(px, y, pw - del_sz - s(6), row_h),
                                action: None,
                                kind: RegionKind::PasswordRow {
                                    site_name: site_label,
                                    username: user_label,
                                },
                            });
                            pane_regions.push(HitRegion {
                                clip: Some(pane_clip),
                                rect: Rect::new(
                                    px + pw - del_sz,
                                    y + (row_h - del_sz) / 2,
                                    del_sz,
                                    del_sz,
                                ),
                                action: Some(PopupAction::DeleteSavedPassword(entry.id)),
                                kind: RegionKind::IconButton {
                                    icon: IconId::Close,
                                },
                            });
                            y += row_h + s(6);
                        }
                    }
                }

                SettingsCategory::Performance => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "Performans".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    push_section(&mut pane_regions, &mut y, "OTOMATİK SEKME UYUTMA");
                    let gap = s(6);
                    let bw5 = (pw - 4 * gap) / 5;
                    for (idx, (mins, lbl)) in [
                        (2u32, "2 dk"),
                        (5, "5 dk"),
                        (10, "10 dk"),
                        (30, "30 dk"),
                        (0, "Kapalı"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw5 + gap), y, bw5, s(32)),
                            action: Some(PopupAction::SetAutoSleepMinutes(mins)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: data.settings.auto_sleep_minutes == mins,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(46);

                    push_section(&mut pane_regions, &mut y, "ÇALIŞMA ALANI GECİKMESİ");
                    let bw4 = (pw - 3 * gap) / 4;
                    for (idx, (secs, lbl)) in [
                        (5u32, "5 sn"),
                        (45, "45 sn"),
                        (120, "2 dk"),
                        (0, "Kapalı"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + idx as i32 * (bw4 + gap), y, bw4, s(32)),
                            action: Some(PopupAction::SetWorkspaceGraceSeconds(secs)),
                            kind: RegionKind::PillButton {
                                label: lbl.to_string(),
                                active: data.settings.workspace_grace_seconds == secs,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(48);

                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(36)),
                        action: Some(PopupAction::SleepBackgroundTabsNow),
                        kind: RegionKind::PillButton {
                            label: "Arka Plan Sekmelerini Şimdi Uyut".to_string(),
                            active: data.live_bg_tab_count > 0,
                            primary: true,
                            disabled: false,
                        },
                    });
                    y += s(42);
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(20)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: format!(
                                "Aktif: {} · Arka Plan: {} · Uykuda: {} · Bellek: {} MB",
                                data.active_tab_count,
                                data.live_bg_tab_count,
                                data.sleeping_tab_count,
                                data.ram_mb
                            ),
                            font_logical: 10,
                            bold: false,
                            mono: true,
                            muted: true,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(32);

                    let can_protect_current = !data.is_private
                        && !data.current_domain.is_empty()
                        && !data
                            .settings
                            .never_sleep_domains
                            .contains(&data.current_domain);
                    let protect_w = s(120);
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw - protect_w - s(8), s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "ASLA UYUTULMAYACAK SİTELER".to_string(),
                            font_logical: 9,
                            bold: true,
                            mono: false,
                            muted: true,
                            align: TextAlign::Left,
                        },
                    });
                    if can_protect_current {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px + pw - protect_w, y - s(2), protect_w, s(26)),
                            action: Some(PopupAction::AddNeverSleepDomain(
                                data.current_domain.clone(),
                            )),
                            kind: RegionKind::PillButton {
                                label: "Bu Siteyi Koru".to_string(),
                                active: true,
                                primary: false,
                                disabled: false,
                            },
                        });
                    }
                    y += s(32);

                    let dom_list: Vec<&String> = data
                        .settings
                        .never_sleep_domains
                        .iter()
                        .take(MAX_NEVER_SLEEP_CHIPS)
                        .collect();
                    if dom_list.is_empty() {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(32)),
                            action: None,
                            kind: RegionKind::InfoBox {
                                text: "Özel koruma listesi boş.".to_string(),
                                mono: false,
                            },
                        });
                        y += s(40);
                    } else {
                        let d_gap = s(8);
                        let d_w = (pw - d_gap) / 2;
                        let d_h = s(28);
                        for (idx, dom) in dom_list.iter().enumerate() {
                            let col = (idx % 2) as i32;
                            let row = (idx / 2) as i32;
                            pane_regions.push(HitRegion {
                                clip: Some(pane_clip),
                                rect: Rect::new(
                                    px + col * (d_w + d_gap),
                                    y + row * (d_h + d_gap),
                                    d_w,
                                    d_h,
                                ),
                                action: (!data.is_private)
                                    .then(|| PopupAction::RemoveNeverSleepDomain((*dom).clone())),
                                kind: RegionKind::Chip {
                                    label: (*dom).clone(),
                                    removable: !data.is_private,
                                },
                            });
                        }
                        y += dom_list.len().div_ceil(2) as i32 * (d_h + d_gap) + s(8);
                    }
                }

                SettingsCategory::Privacy => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "Gizlilik".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Reklam Engelleyici",
                        data.adblock_enabled,
                        PopupAction::ToggleAdblockGlobal,
                    );
                    y += s(4);

                    let refresh_label = if data.adblock_refreshing {
                        "Güncelleniyor..."
                    } else {
                        "Filtre Listelerini Güncelle"
                    };
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(34)),
                        action: (!data.adblock_refreshing)
                            .then_some(PopupAction::RefreshAdblockLists),
                        kind: RegionKind::PillButton {
                            label: refresh_label.to_string(),
                            active: false,
                            primary: true,
                            disabled: data.adblock_refreshing,
                        },
                    });
                    y += s(40);
                    if let Some(ref msg) = data.adblock_refresh_status {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(20)),
                            action: None,
                            kind: RegionKind::StaticLabel {
                                text: msg.clone(),
                                font_logical: 10,
                                bold: false,
                                mono: false,
                                muted: true,
                                align: TextAlign::Left,
                            },
                        });
                        y += s(26);
                    }

                    push_section(&mut pane_regions, &mut y, "DURAKLATILAN SİTELER");
                    let paused: Vec<&String> = data
                        .settings
                        .adblock_paused_domains
                        .iter()
                        .take(MAX_NEVER_SLEEP_CHIPS)
                        .collect();
                    if paused.is_empty() {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(32)),
                            action: None,
                            kind: RegionKind::InfoBox {
                                text: "Duraklatılan site yok.".to_string(),
                                mono: false,
                            },
                        });
                        y += s(44);
                    } else {
                        let d_gap = s(8);
                        let d_w = (pw - d_gap) / 2;
                        let d_h = s(28);
                        for (idx, dom) in paused.iter().enumerate() {
                            let col = (idx % 2) as i32;
                            let row = (idx / 2) as i32;
                            pane_regions.push(HitRegion {
                                clip: Some(pane_clip),
                                rect: Rect::new(
                                    px + col * (d_w + d_gap),
                                    y + row * (d_h + d_gap),
                                    d_w,
                                    d_h,
                                ),
                                action: Some(PopupAction::RemoveAdblockPausedDomain(
                                    (*dom).clone(),
                                )),
                                kind: RegionKind::Chip {
                                    label: (*dom).clone(),
                                    removable: true,
                                },
                            });
                        }
                        y += paused.len().div_ceil(2) as i32 * (d_h + d_gap) + s(12);
                    }

                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Çıkışta Geçmişi Temizle",
                        data.settings.clear_history_on_exit,
                        PopupAction::ToggleClearHistoryOnExit,
                    );
                    y += s(8);

                    push_section(&mut pane_regions, &mut y, "VERİ TEMİZLEME");
                    let gap = s(8);
                    let bw2 = (pw - gap) / 2;
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, bw2, s(34)),
                        action: (!data.is_private).then_some(PopupAction::ClearHistoryNow),
                        kind: RegionKind::PillButton {
                            label: "Tarama Geçmişini Sil".to_string(),
                            active: false,
                            primary: false,
                            disabled: data.is_private,
                        },
                    });
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px + bw2 + gap, y, bw2, s(34)),
                        action: (!data.is_private).then_some(PopupAction::ClearPreviewCacheNow),
                        kind: RegionKind::PillButton {
                            label: "Önizleme Önbelleğini Sil".to_string(),
                            active: false,
                            primary: false,
                            disabled: data.is_private,
                        },
                    });
                    y += s(42);
                    if let Some(ref msg) = data.privacy_status {
                        pane_regions.push(HitRegion {
                            clip: Some(pane_clip),
                            rect: Rect::new(px, y, pw, s(20)),
                            action: None,
                            kind: RegionKind::StaticLabel {
                                text: msg.clone(),
                                font_logical: 10,
                                bold: false,
                                mono: false,
                                muted: true,
                                align: TextAlign::Left,
                            },
                        });
                        y += s(26);
                    }
                }

                SettingsCategory::Updates => {
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(24)),
                        action: None,
                        kind: RegionKind::StaticLabel {
                            text: "İndirme & Güncelleme".to_string(),
                            font_logical: 14,
                            bold: true,
                            mono: false,
                            muted: false,
                            align: TextAlign::Left,
                        },
                    });
                    y += s(34);

                    push_section(&mut pane_regions, &mut y, "İNDİRME KLASÖRÜ");
                    let dl_text = data
                        .settings
                        .download_dir
                        .clone()
                        .unwrap_or_else(|| "Varsayılan (İndirilenler)".to_string());
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, pw, s(34)),
                        action: None,
                        kind: RegionKind::InfoBox {
                            text: dl_text,
                            mono: data.settings.download_dir.is_some(),
                        },
                    });
                    y += s(42);
                    let gap = s(8);
                    let bw2 = (pw - gap) / 2;
                    let has_custom_dir = data.settings.download_dir.is_some();
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, bw2, s(32)),
                        action: Some(PopupAction::PickDownloadDir),
                        kind: RegionKind::PillButton {
                            label: "Klasör Seç".to_string(),
                            active: false,
                            primary: true,
                            disabled: false,
                        },
                    });
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px + bw2 + gap, y, bw2, s(32)),
                        action: has_custom_dir.then_some(PopupAction::ResetDownloadDir),
                        kind: RegionKind::PillButton {
                            label: "Sıfırla".to_string(),
                            active: false,
                            primary: false,
                            disabled: !has_custom_dir,
                        },
                    });
                    y += s(48);

                    push_toggle_row(
                        &mut pane_regions,
                        &mut y,
                        "Açılışta Otomatik Güncelleme Denetimi",
                        data.settings.auto_check_updates,
                        PopupAction::ToggleAutoCheckUpdates,
                    );
                    y += s(10);

                    push_section(
                        &mut pane_regions,
                        &mut y,
                        &format!("GITHUB RELEASES SÜRÜM (v{})", crate::updater::CURRENT_VERSION),
                    );
                    let btn_w = if data.update_available_version.is_some()
                        && data.update_missing_sha256
                        && !data.update_restart_ready
                    {
                        s(156)
                    } else if data.update_available_version.is_some() {
                        s(128)
                    } else {
                        s(108)
                    };
                    let status_w = (pw - btn_w - s(10)).max(80);
                    let status_text = if data.update_status_text.is_empty() {
                        format!("Sürüm v{}", crate::updater::CURRENT_VERSION)
                    } else {
                        data.update_status_text.clone()
                    };
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px, y, status_w, s(34)),
                        action: None,
                        kind: RegionKind::InfoBox {
                            text: status_text,
                            mono: false,
                        },
                    });
                    let (btn_label, btn_action, btn_primary) = if data.update_restart_ready {
                        (
                            "Yeniden Başlat".to_string(),
                            Some(PopupAction::RestartBrowser),
                            true,
                        )
                    } else if let Some(ref ver) = data.update_available_version {
                        if data.update_missing_sha256 {
                            (
                                "Sürüm Sayfasını Aç".to_string(),
                                (!data.update_busy).then_some(PopupAction::OpenReleasePage),
                                true,
                            )
                        } else {
                            let lbl = if data.update_busy {
                                "İndiriliyor...".to_string()
                            } else {
                                format!("v{ver} Kur")
                            };
                            (
                                lbl,
                                (!data.update_busy).then_some(PopupAction::InstallUpdate),
                                true,
                            )
                        }
                    } else {
                        let lbl = if data.update_busy {
                            "Kontrol...".to_string()
                        } else {
                            "Denetle".to_string()
                        };
                        (
                            lbl,
                            (!data.update_busy).then_some(PopupAction::CheckForUpdates),
                            false,
                        )
                    };
                    pane_regions.push(HitRegion {
                        clip: Some(pane_clip),
                        rect: Rect::new(px + pw - btn_w, y, btn_w, s(34)),
                        action: btn_action,
                        kind: RegionKind::PillButton {
                            label: btn_label,
                            active: (data.update_available_version.is_some()
                                || data.update_restart_ready)
                                && !data.update_busy,
                            primary: btn_primary,
                            disabled: data.update_busy,
                        },
                    });
                    y += s(44);
                }
            }

            let content_total_h = (y + s(16)) - pane_clip.y;
            let calc_max = (content_total_h - pane_clip.h).max(0);
            let clamped = scroll_offset.clamp(0, calc_max);
            for r in &mut pane_regions {
                r.rect.y -= clamped;
            }
            regions.extend(pane_regions);
            let max_scroll = calc_max;
            let content_clip = Some(pane_clip);
    (regions, max_scroll, content_clip)
}
