//! Conversions between the wire types and `lodestone-runtime`'s own types,
//! enabled with the `runtime` feature. Both the panel and the agent use these,
//! so a field added on one side cannot silently go missing on the other.

use lodestone_runtime as rt;

use crate::types::{ContainerStats, Exposure, Limits, PowerAction, Software, TemplateSettings};

macro_rules! mirror_enum {
    ($wire:ident <=> $runtime:path { $($variant:ident),+ $(,)? }) => {
        impl From<$runtime> for $wire {
            fn from(value: $runtime) -> Self {
                use $runtime as Runtime;
                match value {
                    $(Runtime::$variant => Self::$variant,)+
                }
            }
        }

        impl From<$wire> for $runtime {
            fn from(value: $wire) -> Self {
                use $runtime as Runtime;
                match value {
                    $($wire::$variant => Runtime::$variant,)+
                }
            }
        }
    };
}

mirror_enum!(Exposure <=> rt::Exposure { Public, Private });
mirror_enum!(Software <=> rt::Software { Vanilla, Paper, Purpur, Fabric, Forge, NeoForge });
mirror_enum!(PowerAction <=> rt::PowerAction { Start, Stop, Restart });

impl From<rt::Limits> for Limits {
    fn from(value: rt::Limits) -> Self {
        let rt::Limits {
            memory_mb,
            cpu_cores,
            pids_limit,
        } = value;
        Self {
            memory_mb,
            cpu_cores,
            pids_limit,
        }
    }
}

impl From<Limits> for rt::Limits {
    fn from(value: Limits) -> Self {
        let Limits {
            memory_mb,
            cpu_cores,
            pids_limit,
        } = value;
        Self {
            memory_mb,
            cpu_cores,
            pids_limit,
        }
    }
}

impl From<rt::TemplateSettings> for TemplateSettings {
    fn from(value: rt::TemplateSettings) -> Self {
        let rt::TemplateSettings {
            env,
            command,
            jar_api,
            software_name,
            container_port,
            exposure,
            network_alias,
        } = value;
        Self {
            env,
            command,
            jar_api,
            software_name,
            container_port,
            exposure: exposure.into(),
            network_alias,
        }
    }
}

impl From<TemplateSettings> for rt::TemplateSettings {
    fn from(value: TemplateSettings) -> Self {
        let TemplateSettings {
            env,
            command,
            jar_api,
            software_name,
            container_port,
            exposure,
            network_alias,
        } = value;
        Self {
            env,
            command,
            jar_api,
            software_name,
            container_port,
            exposure: exposure.into(),
            network_alias,
        }
    }
}

impl From<rt::ContainerStats> for ContainerStats {
    fn from(value: rt::ContainerStats) -> Self {
        let rt::ContainerStats {
            cpu_percent,
            memory_bytes,
            memory_limit_bytes,
        } = value;
        Self {
            cpu_percent,
            memory_bytes,
            memory_limit_bytes,
        }
    }
}

impl From<ContainerStats> for rt::ContainerStats {
    fn from(value: ContainerStats) -> Self {
        let ContainerStats {
            cpu_percent,
            memory_bytes,
            memory_limit_bytes,
        } = value;
        Self {
            cpu_percent,
            memory_bytes,
            memory_limit_bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_runtime_values() {
        let template = rt::TemplateSettings {
            env: vec!["A=1".into()],
            command: Some("run".into()),
            jar_api: Some("https://example.invalid".into()),
            software_name: Some("velocity".into()),
            container_port: Some(8080),
            exposure: rt::Exposure::Private,
            network_alias: Some("server-1".into()),
        };
        let wire: TemplateSettings = template.clone().into();
        let back: rt::TemplateSettings = wire.into();
        assert_eq!(format!("{back:?}"), format!("{template:?}"));

        for software in [rt::Software::Vanilla, rt::Software::NeoForge] {
            let wire: Software = software.into();
            assert_eq!(rt::Software::from(wire), software);
            // Same JSON spelling on both sides.
            assert_eq!(
                serde_json::to_string(&wire).unwrap(),
                serde_json::to_string(&software).unwrap()
            );
        }
        let limits = rt::Limits {
            memory_mb: 1,
            cpu_cores: 2,
            pids_limit: 3,
        };
        assert_eq!(rt::Limits::from(Limits::from(limits)), limits);
    }
}
