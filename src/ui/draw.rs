use std::f64::consts::{FRAC_PI_2, PI};

use gtk::prelude::*;
use gtk::{cairo, pango};

use crate::config::{Config, Slot};
use crate::format;
use crate::model::Snapshot;
use crate::util;

pub struct SlotLayout {
    pub slot: Slot,
    pub x: i32,
    pub width: i32,
}

pub struct SectionLayout {
    pub x: i32,
    pub width: i32,
}

pub struct BarLayout {
    pub slots: Vec<SlotLayout>,
    pub sections: Vec<SectionLayout>,
    pub width: i32,
    pub height: i32,
}

pub fn initial_widths(area: &gtk::DrawingArea, config: &Config) -> Vec<i32> {
    let value_font = font_desc(config, pango::Weight::Semibold);
    config
        .slots
        .iter()
        .map(|slot| {
            let layout = area.create_pango_layout(Some(format::typical_value(slot.metric)));
            layout.set_font_description(Some(&value_font));
            layout.pixel_size().0
        })
        .collect()
}

pub fn measure(
    area: &gtk::DrawingArea,
    config: &Config,
    snapshot: &Snapshot,
    value_widths: &mut Vec<i32>,
) -> BarLayout {
    if value_widths.len() != config.slots.len() {
        *value_widths = initial_widths(area, config);
    }
    let label_font = font_desc(config, pango::Weight::Normal);
    let value_font = font_desc(config, pango::Weight::Semibold);
    let mut slots = Vec::new();
    let mut sections = Vec::new();
    let mut x = config.general.padding_x;
    let mut section_start_x = x;

    for (index, slot) in config.slots.iter().enumerate() {
        if index > 0 && !config.slots[index - 1].same_section(slot) {
            sections.push(SectionLayout {
                x: section_start_x,
                width: x - section_start_x,
            });
            x += config.general.section_gap;
            section_start_x = x;
        }
        let label_layout = area.create_pango_layout(Some(slot.label.as_str()));
        label_layout.set_font_description(Some(&label_font));
        let (label_px, _) = label_layout.pixel_size();
        let label_width = label_px;

        let value_text = format::value(slot, snapshot);
        let value_layout = area.create_pango_layout(Some(value_text.as_str()));
        value_layout.set_font_description(Some(&value_font));
        let (value_px, _) = value_layout.pixel_size();
        let value_width = value_px.max(value_widths[index]);
        value_widths[index] = value_width;

        let width = config.general.slot_padding * 2
            + label_width
            + config.general.label_value_gap
            + value_width;
        slots.push(SlotLayout {
            slot: slot.clone(),
            x,
            width,
        });
        x += width;
    }
    sections.push(SectionLayout {
        x: section_start_x,
        width: x - section_start_x,
    });

    BarLayout {
        slots,
        sections,
        width: x + config.general.padding_x,
        height: config.general.bar_height,
    }
}

pub fn paint(
    ctx: &cairo::Context,
    area: &gtk::DrawingArea,
    layout: &BarLayout,
    config: &Config,
    snapshot: &Snapshot,
    composited: bool,
) {
    let width = layout.width as f64;
    let height = layout.height as f64;

    ctx.set_operator(cairo::Operator::Source);
    ctx.set_source_rgba(0.0, 0.0, 0.0, 0.0);
    let _ = ctx.paint();
    ctx.set_operator(cairo::Operator::Over);

    let background = util::parse_color(&config.general.background_color).unwrap_or(util::Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    let alpha = if composited {
        config.general.background_opacity
    } else {
        1.0
    };
    let background = background.with_alpha(alpha);
    let border = util::parse_color(&config.general.border_color)
        .unwrap_or(util::Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        })
        .with_alpha(config.general.border_opacity);
    for (index, section) in layout.sections.iter().enumerate() {
        let left = if index == 0 { 0.0 } else { section.x as f64 };
        let right = if index + 1 == layout.sections.len() {
            width
        } else {
            (section.x + section.width) as f64
        };
        let panel_width = (right - left).max(0.0);
        rounded_rect(
            ctx,
            left + 0.5,
            0.5,
            (panel_width - 1.0).max(0.0),
            (height - 1.0).max(0.0),
            config.general.corner_radius,
        );
        ctx.set_source_rgba(background.r, background.g, background.b, background.a);
        let _ = ctx.fill_preserve();
        ctx.set_source_rgba(border.r, border.g, border.b, border.a);
        ctx.set_line_width(1.0);
        let _ = ctx.stroke();
    }

    let label_font = font_desc(config, pango::Weight::Normal);
    let value_font = font_desc(config, pango::Weight::Semibold);
    let label_color = util::parse_color(&config.general.label_color).unwrap_or(util::Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    });
    let value_color = util::parse_color(&config.general.value_color).unwrap_or(util::Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    });
    let separator_color = util::parse_color(&config.general.separator_color)
        .unwrap_or(util::Color {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        })
        .with_alpha(config.general.separator_opacity);

    for (index, slot) in layout.slots.iter().enumerate() {
        let label_layout = area.create_pango_layout(Some(slot.slot.label.as_str()));
        label_layout.set_font_description(Some(&label_font));
        let (label_px, label_py) = label_layout.pixel_size();
        let label_width = label_px as f64;
        let label_height = label_py as f64;

        let value_text = format::value(&slot.slot, snapshot);
        let value_layout = area.create_pango_layout(Some(value_text.as_str()));
        value_layout.set_font_description(Some(&value_font));
        let (_, value_py) = value_layout.pixel_size();
        let value_height = value_py as f64;

        let padding = config.general.slot_padding as f64;
        let label_x = slot.x as f64 + padding;
        let value_x = label_x + label_width + config.general.label_value_gap as f64;

        ctx.set_source_rgba(label_color.r, label_color.g, label_color.b, label_color.a);
        ctx.move_to(label_x, (height - label_height) / 2.0);
        pangocairo::functions::show_layout(ctx, &label_layout);

        ctx.set_source_rgba(value_color.r, value_color.g, value_color.b, value_color.a);
        ctx.move_to(value_x, (height - value_height) / 2.0);
        pangocairo::functions::show_layout(ctx, &value_layout);

        let separator = layout
            .slots
            .get(index + 1)
            .is_some_and(|next| slot.slot.same_section(&next.slot));
        if separator {
            let separator_x = slot.x as f64 + slot.width as f64;
            ctx.set_source_rgba(
                separator_color.r,
                separator_color.g,
                separator_color.b,
                separator_color.a,
            );
            ctx.set_line_width(1.0);
            ctx.move_to(separator_x, config.general.padding_y as f64);
            ctx.line_to(separator_x, height - config.general.padding_y as f64);
            let _ = ctx.stroke();
        }
    }
}

fn font_desc(config: &Config, weight: pango::Weight) -> pango::FontDescription {
    let mut desc = pango::FontDescription::new();
    desc.set_family(config.general.font_family.as_str());
    desc.set_size((config.general.font_size_pt * pango::SCALE as f64).round() as i32);
    desc.set_weight(weight);
    desc
}

fn rounded_rect(ctx: &cairo::Context, x: f64, y: f64, width: f64, height: f64, radius: f64) {
    let radius = radius.max(0.0).min(width / 2.0).min(height / 2.0);
    ctx.new_sub_path();
    ctx.arc(x + width - radius, y + radius, radius, -FRAC_PI_2, 0.0);
    ctx.arc(
        x + width - radius,
        y + height - radius,
        radius,
        0.0,
        FRAC_PI_2,
    );
    ctx.arc(x + radius, y + height - radius, radius, FRAC_PI_2, PI);
    ctx.arc(x + radius, y + radius, radius, PI, PI + FRAC_PI_2);
    ctx.close_path();
}
