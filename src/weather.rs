use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "snake_case")]
pub enum WeatherUnit {
    #[default]
    Celsius,
    Fahrenheit,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WeatherCondition {
    #[default]
    Unknown,
    ClearDay,
    ClearNight,
    PartlyCloudyDay,
    PartlyCloudyNight,
    Cloudy,
    Fog,
    Rain,
    Storm,
    Snow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeatherInfo {
    pub temperature_c: Option<f32>,
    pub condition: WeatherCondition,
    pub location: String,
    pub loading: bool,
}

impl Default for WeatherInfo {
    fn default() -> Self {
        Self::loading()
    }
}

impl WeatherInfo {
    pub fn loading() -> Self {
        Self {
            temperature_c: None,
            condition: WeatherCondition::Unknown,
            location: "Local".to_string(),
            loading: true,
        }
    }

    pub fn offline() -> Self {
        Self {
            temperature_c: None,
            condition: WeatherCondition::Unknown,
            location: "Offline".to_string(),
            loading: false,
        }
    }

    pub fn from_wmo_code(temp_c: f32, code: i32, is_day: bool, location: String) -> Self {
        let condition = match code {
            0 => {
                if is_day {
                    WeatherCondition::ClearDay
                } else {
                    WeatherCondition::ClearNight
                }
            }
            1 | 2 => {
                if is_day {
                    WeatherCondition::PartlyCloudyDay
                } else {
                    WeatherCondition::PartlyCloudyNight
                }
            }
            3 => WeatherCondition::Cloudy,
            45 | 48 => WeatherCondition::Fog,
            51..=67 | 80..=82 => WeatherCondition::Rain,
            71..=77 | 85 | 86 => WeatherCondition::Snow,
            95..=99 => WeatherCondition::Storm,
            _ => WeatherCondition::Cloudy,
        };
        Self {
            temperature_c: Some(temp_c),
            condition,
            location,
            loading: false,
        }
    }

    pub fn display_temp(&self, unit: WeatherUnit) -> Option<i32> {
        self.temperature_c.map(|c| match unit {
            WeatherUnit::Celsius => c.round() as i32,
            WeatherUnit::Fahrenheit => (c * 9.0 / 5.0 + 32.0).round() as i32,
        })
    }

    pub fn short_temp(&self, unit: WeatherUnit) -> String {
        if let Some(val) = self.display_temp(unit) {
            format!("{val}°")
        } else if self.loading {
            "...".to_string()
        } else {
            "--°".to_string()
        }
    }

    pub fn condition_label_vi(&self) -> &'static str {
        match self.condition {
            WeatherCondition::Unknown => {
                if self.loading {
                    "Đang cập nhật"
                } else {
                    "Ngoại tuyến"
                }
            }
            WeatherCondition::ClearDay => "Trời quang",
            WeatherCondition::ClearNight => "Đêm quang",
            WeatherCondition::PartlyCloudyDay | WeatherCondition::PartlyCloudyNight => "Ít mây",
            WeatherCondition::Cloudy => "Nhiều mây",
            WeatherCondition::Fog => "Sương mù",
            WeatherCondition::Rain => "Có mưa",
            WeatherCondition::Storm => "Mưa giông",
            WeatherCondition::Snow => "Có tuyết",
        }
    }

    pub fn tooltip_text(&self, unit: WeatherUnit) -> String {
        let unit_suffix = match unit {
            WeatherUnit::Celsius => "°C",
            WeatherUnit::Fahrenheit => "°F",
        };
        if let Some(val) = self.display_temp(unit) {
            if self.location.trim().is_empty() {
                format!("{val}{unit_suffix} • {}", self.condition_label_vi())
            } else {
                format!(
                    "{} • {val}{unit_suffix} • {}",
                    self.location,
                    self.condition_label_vi()
                )
            }
        } else if self.loading {
            "Thời tiết • Đang cập nhật...".to_string()
        } else {
            "Thời tiết • Không có kết nối".to_string()
        }
    }
}

pub fn parse_lat_lon_literal(s: &str) -> Option<(f64, f64)> {
    let trimmed = s.trim();
    let (a, b) = trimmed.split_once(',')?;
    let lat: f64 = a.trim().parse().ok()?;
    let lon: f64 = b.trim().parse().ok()?;
    if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
        Some((lat, lon))
    } else {
        None
    }
}

pub fn parse_ipwho_json(body: &str) -> Option<(String, f64, f64)> {
    let v: Value = serde_json::from_str(body).ok()?;
    if v.get("success").and_then(|s| s.as_bool()) == Some(false) {
        return None;
    }
    let lat = v.get("latitude")?.as_f64()?;
    let lon = v.get("longitude")?.as_f64()?;
    let city = v
        .get("city")
        .and_then(|c| c.as_str())
        .filter(|s| !s.trim().is_empty())
        .or_else(|| v.get("region").and_then(|c| c.as_str()))
        .or_else(|| v.get("country").and_then(|c| c.as_str()))
        .unwrap_or("Local")
        .to_string();
    Some((city, lat, lon))
}

pub fn parse_geocoding_json(body: &str) -> Option<(String, f64, f64)> {
    let v: Value = serde_json::from_str(body).ok()?;
    let first = v.get("results")?.as_array()?.first()?;
    let lat = first.get("latitude")?.as_f64()?;
    let lon = first.get("longitude")?.as_f64()?;
    let name = first
        .get("name")
        .and_then(|n| n.as_str())
        .unwrap_or("Local")
        .to_string();
    Some((name, lat, lon))
}

pub fn parse_open_meteo_json(body: &str, location: String) -> Option<WeatherInfo> {
    let v: Value = serde_json::from_str(body).ok()?;
    let cur = v.get("current")?;
    let temp = cur.get("temperature_2m")?.as_f64()? as f32;
    let code = cur.get("weather_code")?.as_i64().unwrap_or(0) as i32;
    let is_day = cur.get("is_day").and_then(|d| d.as_i64()).unwrap_or(1) != 0;
    Some(WeatherInfo::from_wmo_code(temp, code, is_day, location))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClockSnapshot {
    pub time_hhmm: String,
    pub date_short: String,
    pub tooltip_full: String,
    pub minute_key: u32,
}

impl ClockSnapshot {
    pub fn from_parts(
        year: u16,
        month: u16,
        day: u16,
        weekday: u16,
        hour: u16,
        minute: u16,
    ) -> Self {
        let day_name = match weekday {
            0 => "Chủ Nhật",
            1 => "Thứ Hai",
            2 => "Thứ Ba",
            3 => "Thứ Tư",
            4 => "Thứ Năm",
            5 => "Thứ Sáu",
            6 => "Thứ Bảy",
            _ => "",
        };
        let time_hhmm = format!("{hour:02}:{minute:02}");
        let date_short = format!("{day:02}/{month:02}");
        let tooltip_full = if day_name.is_empty() {
            format!("{day:02}/{month:02}/{year:04} • {time_hhmm}")
        } else {
            format!("{day_name}, {day:02}/{month:02}/{year:04} • {time_hhmm}")
        };
        let minute_key = (year as u32) * 525_600
            + (month as u32) * 44_640
            + (day as u32) * 1_440
            + (hour as u32) * 60
            + (minute as u32);
        Self {
            time_hhmm,
            date_short,
            tooltip_full,
            minute_key,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lat_lon_and_validates_bounds() {
        assert_eq!(parse_lat_lon_literal("21.0285, 105.8542"), Some((21.0285, 105.8542)));
        assert_eq!(parse_lat_lon_literal("95.0, 10.0"), None);
        assert_eq!(parse_lat_lon_literal("Hanoi"), None);
    }

    #[test]
    fn parses_ipwho_and_geocoding_and_open_meteo_json() {
        let ip_json = r#"{"success":true,"city":"Ho Chi Minh City","latitude":10.82,"longitude":106.63}"#;
        assert_eq!(
            parse_ipwho_json(ip_json),
            Some(("Ho Chi Minh City".to_string(), 10.82, 106.63))
        );

        let geo_json = r#"{"results":[{"name":"Hanoi","latitude":21.0245,"longitude":105.8412}]}"#;
        assert_eq!(
            parse_geocoding_json(geo_json),
            Some(("Hanoi".to_string(), 21.0245, 105.8412))
        );

        let met_json = r#"{"current":{"temperature_2m":27.6,"weather_code":63,"is_day":1}}"#;
        let info = parse_open_meteo_json(met_json, "Hanoi".to_string()).expect("open meteo");
        assert_eq!(info.condition, WeatherCondition::Rain);
        assert_eq!(info.short_temp(WeatherUnit::Celsius), "28°");
        assert_eq!(info.short_temp(WeatherUnit::Fahrenheit), "82°");
        assert_eq!(info.tooltip_text(WeatherUnit::Celsius), "Hanoi • 28°C • Có mưa");
    }

    #[test]
    fn wmo_day_and_night_mapping_works() {
        let day = WeatherInfo::from_wmo_code(30.0, 0, true, "Da Nang".to_string());
        assert_eq!(day.condition, WeatherCondition::ClearDay);
        let night = WeatherInfo::from_wmo_code(24.0, 0, false, "Da Nang".to_string());
        assert_eq!(night.condition, WeatherCondition::ClearNight);
        let storm = WeatherInfo::from_wmo_code(25.0, 95, true, "Hue".to_string());
        assert_eq!(storm.condition, WeatherCondition::Storm);
    }

    #[test]
    fn clock_snapshot_formats_vietnamese_date_and_minute_key() {
        let c1 = ClockSnapshot::from_parts(2026, 12, 7, 1, 9, 7);
        let c2 = ClockSnapshot::from_parts(2026, 12, 7, 1, 9, 8);
        assert_eq!(c1.time_hhmm, "09:07");
        assert_eq!(c1.date_short, "07/12");
        assert_eq!(c1.tooltip_full, "Thứ Hai, 07/12/2026 • 09:07");
        assert_ne!(c1.minute_key, c2.minute_key);
    }
}
