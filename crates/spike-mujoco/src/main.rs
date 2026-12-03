//! Throwaway spike: run the baseline mass-spring-damper case through MuJoCo
//! (via the mujoco-rs binding) and compare with the analytical reference using
//! the same comparison and normalizer as the RK4 baseline. Not part of the product.

use mujoco_rs::prelude::*;
use novaloop_core::baseline::{
    compare_to_reference, run, Diagnostics, Sample, SimConfig, Trajectory,
};
use novaloop_core::normalize::normalize;
use novaloop_core::reference::MassSpringDamper;

fn mj_run(sys: &MassSpringDamper, cfg: &SimConfig, integrator: &str) -> Trajectory {
    let n = cfg.steps().unwrap();
    let xml = format!(
        r#"<mujoco>
  <option timestep="{dt}" integrator="{integrator}" gravity="0 0 0"/>
  <worldbody>
    <body name="m" pos="0 0 0">
      <joint name="s" type="slide" axis="1 0 0" stiffness="{k}" damping="{c}" springref="0"/>
      <geom type="sphere" size="0.05" mass="{m}"/>
    </body>
  </worldbody>
</mujoco>"#,
        dt = cfg.dt_s,
        k = sys.stiffness_n_per_m,
        c = sys.damping_n_s_per_m,
        m = sys.mass_kg,
    );
    let model = MjModel::from_xml_string(&xml).expect("model");
    let mut data = MjData::new(&model);
    data.qpos_mut()[0] = sys.x0_m;
    data.qvel_mut()[0] = sys.v0_m_per_s;
    let mut samples = Vec::with_capacity(n + 1);
    let (mut mx, mut mv) = (0.0f64, 0.0f64);
    let mut rec = |data: &MjData<_>, i: usize| {
        let (x, v) = (data.qpos()[0], data.qvel()[0]);
        mx = mx.max(x.abs());
        mv = mv.max(v.abs());
        samples.push(Sample { t_s: i as f64 * cfg.dt_s, x_m: x, v_m_per_s: v });
    };
    rec(&data, 0);
    for i in 1..=n {
        data.step();
        rec(&data, i);
    }
    Trajectory {
        system: *sys,
        config: *cfg,
        samples,
        diagnostics: Diagnostics { steps: n, max_abs_x_m: mx, max_abs_v_m_per_s: mv },
    }
}

fn main() {
    let sys = MassSpringDamper {
        mass_kg: 1.0,
        stiffness_n_per_m: 100.0,
        damping_n_s_per_m: 2.0,
        x0_m: 0.1,
        v0_m_per_s: 0.0,
    };
    println!("tolerance on max|x error| = {:.1e} m (1e-3 * |x0|)", 1e-3 * sys.x0_m.abs());
    println!("{:<18}{:>9}{:>14}{:>12}{:>12}", "solver", "dt", "max|dx| (m)", "logdec err", "interval err");
    for &dt in &[1e-2, 1e-3, 1e-4] {
        let cfg = SimConfig { dt_s: dt, t_end_s: 2.0 };
        report("rk4 baseline", dt, &run(&sys, &cfg).unwrap());
        for integ in ["Euler", "implicitfast", "implicit", "RK4"] {
            report(&format!("mujoco {integ}"), dt, &mj_run(&sys, &cfg, integ));
        }
    }
    extras();
}

fn extras() {
    let sys = MassSpringDamper { mass_kg: 2.0, stiffness_n_per_m: 200.0, damping_n_s_per_m: 4.0, x0_m: 0.1, v0_m_per_s: 0.0 };
    let cfg = SimConfig { dt_s: 1e-3, t_end_s: 2.0 };
    println!("\nmass 2 kg, same wn and zeta, dt=1e-3");
    report("mujoco RK4", 1e-3, &mj_run(&sys, &cfg, "RK4"));
    let a = mj_run(&sys, &cfg, "RK4");
    let b = mj_run(&sys, &cfg, "RK4");
    let same = a.samples.iter().zip(&b.samples).all(|(p, q)| p.x_m.to_bits() == q.x_m.to_bits() && p.v_m_per_s.to_bits() == q.v_m_per_s.to_bits());
    println!("bitwise identical repeat run: {same}");
    let base = MassSpringDamper { mass_kg: 1.0, stiffness_n_per_m: 100.0, damping_n_s_per_m: 2.0, x0_m: 0.1, v0_m_per_s: 0.0 };
    let cfg = SimConfig { dt_s: 1e-4, t_end_s: 2.0 };
    let t0 = std::time::Instant::now();
    let _ = mj_run(&base, &cfg, "RK4");
    let tm = t0.elapsed();
    let t0 = std::time::Instant::now();
    let _ = run(&base, &cfg).unwrap();
    println!("20000 steps wall time: mujoco RK4 {:?}, rk4 baseline {:?}", tm, t0.elapsed());
}

fn report(label: &str, dt: f64, t: &Trajectory) {
    let e = compare_to_reference(t).unwrap();
    let norm = normalize(t);
    let zeta = t.system.damping_ratio();
    let wd = t.system.damped_frequency_rad_per_s().unwrap();
    let logdec = 2.0 * std::f64::consts::PI * zeta / (1.0 - zeta * zeta).sqrt();
    let interval = std::f64::consts::TAU / wd;
    let rel = |name: &str, r: f64| -> String {
        match norm.observations.iter().find(|o| o.name == name) {
            Some(o) => format!("{:.2e}", ((o.quantity.value - r) / r).abs()),
            None => "n/a".into(),
        }
    };
    println!("{:<18}{:>9.0e}{:>14.3e}{:>12}{:>12}", label, dt, e.max_abs_x_m, rel("log_decrement", logdec), rel("peak_interval", interval));
}
