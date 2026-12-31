//! 日志初始化 + 格式化。
//!
//! 不是业务逻辑：这里只管「日志长什么样、什么级别输出」。
//!
//! 为什么不用 env_logger：sqlx 发的是 tracing **结构化**事件
//! （message 是 SQL 摘要，`db.statement` 才是完整 SQL，另有
//! `elapsed` / `rows_affected` / `rows_returned`）。env_logger 认不得结构化字段，
//! 只能把它们原样拼成 `db.statement="\n\nSELECT \"sessions\"..."` —— 带引号转义的
//! 一坨。tracing-subscriber 的 `fmt` 能读，这里再包一层 `FormatEvent`，
//! 把 sqlx::query 打成一行可读 SQL。
//!
//! 默认输出级别：`sqlx::query=debug`；其它按 `RUST_LOG` 覆盖。

use tracing::{Event, Subscriber};
use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::FormatTime;
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::EnvFilter;

/// 初始化日志。在 `main` 里尽早调一次。
pub fn init_logging() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("sqlx::query=debug"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .event_format(SqlFriendlyFormat)
        .init();
}

/// 把 sqlx::query 的字段压成一行可读 SQL。
struct SqlFriendlyFormat;

impl<S, N> FormatEvent<S, N> for SqlFriendlyFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> std::fmt::Result {
        tracing_subscriber::fmt::time::SystemTime.format_time(&mut writer)?;
        write!(writer, " {:<5} ", event.metadata().level())?;

        let mut f = SqlFields::default();
        event.record(&mut f);

        if let Some(sql) = &f.sql {
            // db.statement 自带 "\n\n<SQL>\n"，压成单行
            let one_line = sql.split_whitespace().collect::<Vec<_>>().join(" ");
            write!(writer, "{one_line}")?;
        }
        if let Some(el) = &f.elapsed {
            write!(writer, "  {el}")?;
        }
        if let Some(a) = f.affected {
            write!(writer, "  affected={a}")?;
        }
        if let Some(r) = f.returned {
            write!(writer, "  returned={r}")?;
        }
        writeln!(writer)
    }
}

#[derive(Default)]
struct SqlFields {
    sql: Option<String>,
    elapsed: Option<String>,
    affected: Option<u64>,
    returned: Option<u64>,
}

impl tracing::field::Visit for SqlFields {
    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        match field.name() {
            "db.statement" => self.sql = Some(value.to_string()),
            "elapsed" => self.elapsed = Some(value.to_string()),
            _ => {}
        }
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        match field.name() {
            "rows_affected" => self.affected = Some(value),
            "rows_returned" => self.returned = Some(value),
            _ => {}
        }
    }

    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "elapsed" {
            self.elapsed = Some(format!("{value:?}"));
        }
    }
}
