use folio_pulse_core::domain::dca::BuyChartMarker;
use folio_pulse_core::domain::money::format_eur;
use folio_pulse_core::domain::portfolio::PortfolioHistoryPoint;
use crate::ui::theme;
use chrono::{Datelike, Duration, NaiveDate, Utc};
use egui::{Color32, RichText, Ui};
use egui_plot::{Legend, Line, LineStyle, MarkerShape, Plot, PlotPoints, Points};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartRange {
    M1,
    M3,
    M6,
    Ytd,
    Y1,
    All,
}

impl ChartRange {
    pub const ALL: [ChartRange; 6] = [
        ChartRange::M1,
        ChartRange::M3,
        ChartRange::M6,
        ChartRange::Ytd,
        ChartRange::Y1,
        ChartRange::All,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ChartRange::M1 => "1M",
            ChartRange::M3 => "3M",
            ChartRange::M6 => "6M",
            ChartRange::Ytd => "YTD",
            ChartRange::Y1 => "1Y",
            ChartRange::All => "ALL",
        }
    }

    fn start_date(self, today: NaiveDate) -> Option<NaiveDate> {
        match self {
            ChartRange::M1 => Some(today - Duration::days(30)),
            ChartRange::M3 => Some(today - Duration::days(90)),
            ChartRange::M6 => Some(today - Duration::days(180)),
            ChartRange::Ytd => NaiveDate::from_ymd_opt(today.year(), 1, 1),
            ChartRange::Y1 => Some(today - Duration::days(365)),
            ChartRange::All => None,
        }
    }
}

pub fn render_performance_chart(
    ui: &mut Ui,
    range: &mut ChartRange,
    show_buy_markers: &mut bool,
    history: &[PortfolioHistoryPoint],
    buy_markers: &[BuyChartMarker],
    card_width: f32,
    card_height: f32,
) {
    let inner_w = (card_width - 34.0).max(200.0);
    let inner_h = (card_height - 34.0).max(200.0);
    let plot_h = (inner_h - 40.0).max(180.0);

    theme::card_frame().show(ui, |ui| {
        ui.set_min_width(inner_w);
        ui.set_max_width(inner_w);
        ui.set_min_height(inner_h);

        ui.vertical(|ui| {
            ui.set_width(inner_w);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Portfolio Performance (EUR)")
                        .size(15.0)
                        .strong()
                        .color(theme::TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for r in ChartRange::ALL.iter().rev() {
                        if ui.selectable_label(*range == *r, r.label()).clicked() {
                            *range = *r;
                        }
                    }
                    ui.separator();
                    ui.checkbox(show_buy_markers, "DCA Markers");
                });
            });

            ui.add_space(10.0);

            let today = Utc::now().date_naive();
            let cutoff = range.start_date(today);
            let filtered: Vec<&PortfolioHistoryPoint> = history
                .iter()
                .filter(|p| cutoff.map(|c| p.date >= c).unwrap_or(true))
                .collect();

            if filtered.is_empty() {
                ui.allocate_ui(egui::vec2(inner_w, plot_h), |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new(
                                "Add purchases and refresh prices to view your EUR performance curve.",
                            )
                            .color(theme::TEXT_MUTED)
                            .size(13.0),
                        );
                    });
                });
                return;
            }

            let origin = filtered[0].date;
            let value_points: PlotPoints<'_> = filtered
                .iter()
                .map(|p| {
                    let x = (p.date - origin).num_days() as f64;
                    [x, p.market_value_eur]
                })
                .collect();
            let cost_points: PlotPoints<'_> = filtered
                .iter()
                .map(|p| {
                    let x = (p.date - origin).num_days() as f64;
                    [x, p.cost_basis_eur]
                })
                .collect();

            let filtered_markers: Vec<&BuyChartMarker> = buy_markers
                .iter()
                .filter(|m| cutoff.map(|c| m.date >= c).unwrap_or(true))
                .collect();

            let marker_lookup: HashMap<i64, String> = filtered_markers
                .iter()
                .map(|m| ((m.date - origin).num_days(), m.summary_label.clone()))
                .collect();

            let marker_plot_points: PlotPoints<'_> = filtered_markers
                .iter()
                .map(|m| {
                    let x = (m.date - origin).num_days() as f64;
                    [x, m.portfolio_value_eur]
                })
                .collect();

            let value_line = Line::new(value_points)
                .name("Portfolio Value")
                .color(theme::ACCENT_BLUE)
                .width(2.2_f32)
                .fill(0.0_f32);
            let cost_line = Line::new(cost_points)
                .name("Invested (Cost Basis)")
                .color(Color32::from_rgb(148, 163, 184))
                .width(1.6_f32)
                .style(LineStyle::dashed_dense());
            let buy_dots = Points::new(marker_plot_points)
                .name("DCA / Buy")
                .color(theme::ACCENT_CYAN)
                .shape(MarkerShape::Circle)
                .radius(4.5_f32)
                .filled(true);

            let show_markers = *show_buy_markers && !filtered_markers.is_empty();

            Plot::new("portfolio_performance_plot")
                .width(inner_w)
                .height(plot_h)
                .legend(Legend::default())
                .allow_scroll(false)
                .allow_boxed_zoom(true)
                .x_axis_formatter(move |mark, _range| {
                    let d = origin + Duration::days(mark.value.round() as i64);
                    d.format("%b %d").to_string()
                })
                .y_axis_formatter(|mark, _range| format_eur(mark.value))
                .label_formatter(move |name, pt| {
                    let day_offset = pt.x.round() as i64;
                    let d = origin + Duration::days(day_offset);
                    if name == "DCA / Buy"
                        && let Some(detail) = marker_lookup.get(&day_offset)
                    {
                        return format!(
                            "{}\n{}\nPortfolio: {}",
                            d.format("%Y-%m-%d"),
                            detail,
                            format_eur(pt.y)
                        );
                    }
                    if name.is_empty() {
                        format!("{}\n{}", d.format("%Y-%m-%d"), format_eur(pt.y))
                    } else {
                        format!("{name}\n{}\n{}", d.format("%Y-%m-%d"), format_eur(pt.y))
                    }
                })
                .show(ui, |plot_ui| {
                    plot_ui.line(value_line);
                    plot_ui.line(cost_line);
                    if show_markers {
                        plot_ui.points(buy_dots);
                    }
                });
        });
    });
}
