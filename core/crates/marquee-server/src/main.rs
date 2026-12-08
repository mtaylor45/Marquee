use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use clap::{Parser, Subcommand};
use tower_http::cors::CorsLayer;
use tower_http::services::{ServeDir, ServeFile};

use marquee_fseq::{Compression, Version};
use marquee_render::{render_show, DegradeOptions};
use marquee_server::{
    api, demo, driver_factory, dry_run_factory, engine::Engine, ma, plugins::PluginManager,
    project::Project, showrunner,
};

#[derive(Parser)]
#[command(
    name = "marquee",
    version,
    about = "Marquee — self-hosted, ecosystem-agnostic light show server"
)]
struct Cli {
    /// Project folder.
    #[arg(
        long,
        short,
        env = "MARQUEE_PROJECT",
        default_value = "./project",
        global = true
    )]
    project: PathBuf,
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run the show server (API, WebSocket, MCP, scheduler, output engine).
    Serve {
        #[arg(long, env = "MARQUEE_LISTEN", default_value = "0.0.0.0:8070")]
        listen: SocketAddr,
        /// Built web editor to serve at `/`.
        #[arg(long, env = "MARQUEE_WEB", default_value = "./web/build")]
        web: PathBuf,
        /// Bearer token required for the API (recommended behind a proxy too).
        #[arg(long, env = "MARQUEE_TOKEN")]
        token: Option<String>,
        /// Log output instead of driving real devices.
        #[arg(long, env = "MARQUEE_DRY_RUN")]
        dry_run: bool,
    },
    /// Write a demo project matching the phase-1 rig.
    Demo,
    /// Render a sequence to FSEQ (T0/T1 devices).
    Render {
        sequence: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value = "zstd")]
        compression: String,
        #[arg(long, default_value_t = 2)]
        version: u8,
    },
    /// Show what each device will actually do for a sequence (tier, events).
    Explain { sequence: String },
    /// Import an xLights sequence (.xsq).
    ImportXsq { file: PathBuf, name: String },
    /// Import an xLights layout (xlights_rgbeffects.xml).
    ImportLayout { file: PathBuf },
    /// Discover Govee and LIFX devices on the LAN.
    Discover {
        #[arg(long)]
        add: bool,
    },
    /// Catalog and device setup.
    #[command(subcommand)]
    Setup(SetupCmd),
    /// Run protocol simulators (Govee + LIFX + DDP capture) on localhost.
    Sim,
}

#[derive(Subcommand)]
enum SetupCmd {
    /// List ecosystems and their models.
    Catalog,
    /// Add every device and group from a plan file (skips existing ids).
    Apply { plan: PathBuf },
    /// Connect an ecosystem, e.g. `setup connect home-assistant url=http://ha:8123 token=…`.
    Connect {
        ecosystem: String,
        params: Vec<String>,
    },
    /// Show what an ecosystem offers, with suggested models.
    Discover { ecosystem: String },
    /// Fill `address: "discover"` placeholders from what the ecosystem finds.
    Resolve { ecosystem: String },
    /// Set a device's address by hand, e.g. when discovery can't cross VLANs:
    /// `setup address roof 192.168.10.59`.
    Address { device: String, address: String },
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();
    let cli = Cli::parse();
    let project = Project::open(&cli.project)?;
    match cli.cmd {
        Command::Serve {
            listen,
            web,
            token,
            dry_run,
        } => {
            let plugins = PluginManager::new(project.clone());
            let engine = Engine::start(if dry_run {
                dry_run_factory()
            } else {
                driver_factory(project.clone(), plugins.clone())
            });
            let ma_cfg = project.settings()?.music_assistant;
            let ma_client = ma_cfg
                .as_ref()
                .map(|m| ma::MaClient::spawn(m.url.clone(), m.token.clone(), m.player_id.clone()));
            let show = marquee_server::showmode::ShowMode::new(
                project.clone(),
                engine.clone(),
                ma_client,
                ma_cfg.map(|m| m.url).unwrap_or_default(),
                listen.port(),
            );
            tokio::spawn(showrunner::run(
                project.clone(),
                engine.clone(),
                show.clone(),
            ));
            let state = api::AppState {
                project,
                engine,
                token: token.filter(|t| !t.is_empty()),
                plugins,
                show,
            };
            let index = web.join("index.html");
            let app = api::router(state)
                .fallback_service(ServeDir::new(&web).fallback(ServeFile::new(index)))
                .layer(CorsLayer::permissive());
            tracing::info!(%listen, dry_run, "marquee serving");
            let l = tokio::net::TcpListener::bind(listen).await?;
            axum::serve(l, app).await?;
        }
        Command::Demo => {
            demo::write(&project)?;
            println!("demo project written to {}", project.root.display());
        }
        Command::Render {
            sequence,
            out,
            compression,
            version,
        } => {
            let seq = project.sequence(&sequence)?;
            let devices = project.devices()?;
            let show = render_show(
                &project.layout()?,
                &devices,
                &seq,
                &DegradeOptions::default(),
            );
            let (f, map) = marquee_render::export::to_fseq(&show, &devices, seq.audio.as_deref());
            let c = match compression.as_str() {
                "none" => Compression::None,
                "zlib" => Compression::Zlib,
                _ => Compression::Zstd,
            };
            let v = if version == 1 {
                Version::V1
            } else {
                Version::V2
            };
            std::fs::write(&out, f.to_bytes(v, c)?)?;
            println!(
                "{} frames × {} channels → {}",
                f.frames,
                f.channels,
                out.display()
            );
            for (id, start, n) in map.entries {
                println!("  {id}: channels {}..{}", start + 1, start + n);
            }
        }
        Command::Explain { sequence } => {
            let seq = project.sequence(&sequence)?;
            let devices = project.devices()?;
            let show = render_show(
                &project.layout()?,
                &devices,
                &seq,
                &DegradeOptions::default(),
            );
            println!(
                "{:<12} {:<20} {:<4} {:>8} {:>10}",
                "device", "driver", "tier", "events", "kind"
            );
            for d in &devices {
                let p = &show.programs[&d.id];
                let kind = match p {
                    marquee_render::DeviceProgram::Frames { .. } => "frames",
                    marquee_render::DeviceProgram::Keyframes { .. } => "keyframes",
                    marquee_render::DeviceProgram::Cues { .. } => "cues",
                };
                println!(
                    "{:<12} {:<20} {:<4} {:>8} {:>10}",
                    d.id,
                    d.driver,
                    format!("{:?}", d.tier),
                    p.len(),
                    kind
                );
            }
        }
        Command::ImportXsq { file, name } => {
            let (seq, report) = marquee_interop::xsq::import(
                &std::fs::read_to_string(&file).with_context(|| file.display().to_string())?,
            )?;
            project.save_sequence(&name, &seq)?;
            println!("imported {} effects into {name}", seq.effects().count());
            for n in report.notes {
                println!("  lossy: {n}");
            }
        }
        Command::ImportLayout { file } => {
            let i = marquee_interop::rgbeffects::parse(&std::fs::read_to_string(&file)?)?;
            project.save_layout(&i.layout)?;
            let mut devices = project.devices()?;
            devices.extend(i.devices.into_iter().filter(|d| {
                !project
                    .devices()
                    .unwrap_or_default()
                    .iter()
                    .any(|x| x.id == d.id)
            }));
            project.save_devices(&devices)?;
            println!(
                "imported {} fixtures, {} groups",
                i.layout.fixtures.len(),
                i.layout.groups.len()
            );
            for n in i.report.notes {
                println!("  lossy: {n}");
            }
        }
        Command::Discover { add } => {
            let t = Duration::from_secs(3);
            let mut found = marquee_drivers::discovery::govee(
                t,
                None,
                marquee_drivers::proto::govee::REPLY_PORT,
            )?;
            found.extend(marquee_drivers::discovery::lifx(t, None)?);
            for f in &found {
                println!("{:<6} {:<20} {:<16} {}", f.driver, f.id, f.address, f.model);
            }
            if add {
                let mut devices = project.devices()?;
                for f in found {
                    if !devices.iter().any(|d| d.id == f.id) {
                        devices.push(f.into_device());
                    }
                }
                project.save_devices(&devices)?;
            }
        }
        Command::Setup(cmd) => {
            let plugins = PluginManager::new(project.clone());
            match cmd {
                SetupCmd::Catalog => {
                    let cat = project.catalog()?;
                    for e in &cat.ecosystems {
                        println!(
                            "{} ({}){}",
                            e.name,
                            e.id,
                            if e.available() { "" } else { " — planned" }
                        );
                        for m in cat.models_for(&e.id) {
                            println!("    {:<24} {} [{}]", m.id, m.name, m.support.level);
                        }
                    }
                }
                SetupCmd::Apply { plan } => {
                    let plan: marquee_server::setup::Plan =
                        serde_json::from_str(&std::fs::read_to_string(&plan)?)?;
                    let r = marquee_server::setup::apply(&project, &plan)?;
                    println!(
                        "added {} devices, skipped {} existing, {} groups",
                        r.added.len(),
                        r.skipped.len(),
                        r.groups.len()
                    );
                }
                SetupCmd::Connect { ecosystem, params } => {
                    let mut m = serde_json::Map::new();
                    for kv in params {
                        let (k, v) = kv
                            .split_once('=')
                            .context("parameters look like key=value")?;
                        m.insert(k.into(), v.into());
                    }
                    let stored = tokio::task::spawn_blocking(move || {
                        marquee_server::ecosystems::connect(&project, &plugins, &ecosystem, m)
                    })
                    .await??;
                    println!("connected: {}", serde_json::Value::Object(stored));
                }
                SetupCmd::Discover { ecosystem } => {
                    let found =
                        marquee_server::ecosystems::discover(&project, &plugins, &ecosystem)?;
                    if found.is_empty() {
                        println!("Nothing answered. Check the devices are powered and (for Govee) have LAN Control on.");
                        println!("Discovery only reaches devices on this host's own network; for lights on other VLANs,");
                        println!("set addresses with `marquee setup address <device> <ip>`.");
                    }
                    for c in found {
                        println!(
                            "{:<28} {:<22} {:<16} {}{}",
                            c.name,
                            c.address,
                            c.reported,
                            c.suggested_model.unwrap_or_default(),
                            if c.added { " (added)" } else { "" }
                        );
                    }
                }
                SetupCmd::Resolve { ecosystem } => {
                    let found =
                        marquee_server::ecosystems::discover(&project, &plugins, &ecosystem)?;
                    let assigned = marquee_server::setup::resolve(&project, &ecosystem, &found)?;
                    if assigned.is_empty() {
                        println!(
                            "No addresses assigned ({} device(s) answered).",
                            found.len()
                        );
                    }
                    for (id, addr) in assigned {
                        println!("{id} → {addr}");
                    }
                }
                SetupCmd::Address { device, address } => {
                    let mut devices = project.devices()?;
                    let d = devices
                        .iter_mut()
                        .find(|d| d.id == device)
                        .with_context(|| {
                            format!("no device {device}; ids are listed on the Devices page")
                        })?;
                    d.address = address.clone();
                    project.save_devices(&devices)?;
                    println!("{device} → {address}");
                }
            }
        }
        Command::Sim => {
            use marquee_drivers::sim;
            let g = sim::govee_light(
                "127.0.0.1:4003",
                "H705A",
                "SI:MU:LA:TE:D0:01",
                marquee_drivers::proto::govee::REPLY_PORT,
            )?;
            let l = sim::lifx_bulb("127.0.0.1:56700", [0xd0, 0x73, 0xd5, 0, 0, 1])?;
            let d = sim::UdpCapture::bind("127.0.0.1:4048")?;
            println!(
                "simulators: govee {} · lifx {} · ddp {} — Ctrl-C to stop",
                g.addr, l.addr, d.addr
            );
            let mut last = (0, 0, 0);
            loop {
                tokio::time::sleep(Duration::from_secs(1)).await;
                let now = (
                    g.packets.lock().unwrap().len(),
                    l.packets.lock().unwrap().len(),
                    d.packets.lock().unwrap().len(),
                );
                if now != last {
                    println!("packets: govee {} lifx {} ddp {}", now.0, now.1, now.2);
                    last = now;
                }
            }
        }
    }
    Ok(())
}
