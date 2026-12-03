//! Throwaway spike: run the baseline mass-spring-damper case through Rapier
//! (f64 build) and compare with the analytical reference using the same
//! comparison and normalizer as the RK4 baseline. Not part of the product.

use novaloop_core::baseline::{
    compare_to_reference, run, Diagnostics, Sample, SimConfig, Trajectory,
};
use novaloop_core::normalize::normalize;
use novaloop_core::reference::MassSpringDamper;
use rapier3d_f64::prelude::*;

fn rapier_run(sys: &MassSpringDamper, cfg: &SimConfig, iters: usize, force_based: bool) -> Trajectory {
    let n = cfg.steps().unwrap();
    let mut w = PhysicsWorld::default();
    w.gravity = Vector::ZERO;
    w.integration_parameters.dt = cfg.dt_s;
    w.integration_parameters.num_solver_iterations = iters;
    let anchor = w.insert_body(RigidBodyBuilder::fixed());
    let body = w.insert_body(
        RigidBodyBuilder::dynamic()
            .translation(Vector::new(sys.x0_m, 0.0, 0.0))
            .linvel(Vector::new(sys.v0_m_per_s, 0.0, 0.0))
            .additional_mass(sys.mass_kg)
            .can_sleep(false),
    );
    let mut j = PrismaticJointBuilder::new(Vector::X).motor_position(
        0.0,
        sys.stiffness_n_per_m,
        sys.damping_n_s_per_m,
    );
    if force_based {
        j = j.motor_model(MotorModel::ForceBased);
    }
    w.insert_impulse_joint(anchor, body, j);

    let mut samples = Vec::with_capacity(n + 1);
    let (mut mx, mut mv) = (0.0f64, 0.0f64);
    let rec = |w: &PhysicsWorld, i: usize, samples: &mut Vec<Sample>, mx: &mut f64, mv: &mut f64| {
        let b = &w.bodies[body];
        let (x, v) = (b.translation().x, b.linvel().x);
        *mx = mx.max(x.abs());
        *mv = mv.max(v.abs());
        samples.push(Sample { t_s: i as f64 * cfg.dt_s, x_m: x, v_m_per_s: v });
    };
    rec(&w, 0, &mut samples, &mut mx, &mut mv);
    for i in 1..=n {
        w.step();
        rec(&w, i, &mut samples, &mut mx, &mut mv);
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
    println!("{:<14}{:>9}{:>7}{:>14}{:>12}{:>12}", "solver", "dt", "iters", "max|dx| (m)", "logdec err", "interval err");
    for &dt in &[1e-2, 1e-3, 1e-4] {
        let cfg = SimConfig { dt_s: dt, t_end_s: 2.0 };
        let base = run(&sys, &cfg).unwrap();
        report("rk4 baseline", dt, 0, &base);
        for &(label, fb) in &[("rapier accel", false), ("rapier force", true)] {
            for &it in &[4usize, 16] {
                report(label, dt, it, &rapier_run(&sys, &cfg, it, fb));
            }
        }
    }
    extras();
}

fn extras() {
    // Mass dependence of the motor model: m=2, k=200, c=4 has the same wn and zeta as the base case.
    let sys = MassSpringDamper { mass_kg: 2.0, stiffness_n_per_m: 200.0, damping_n_s_per_m: 4.0, x0_m: 0.1, v0_m_per_s: 0.0 };
    let cfg = SimConfig { dt_s: 1e-4, t_end_s: 2.0 };
    println!("\nmass 2 kg, same wn and zeta, dt=1e-4, iters=16");
    report("rapier accel", 1e-4, 16, &rapier_run(&sys, &cfg, 16, false));
    report("rapier force", 1e-4, 16, &rapier_run(&sys, &cfg, 16, true));
    // Determinism on this platform: two identical runs, bitwise comparison.
    let a = rapier_run(&sys, &cfg, 16, true);
    let b = rapier_run(&sys, &cfg, 16, true);
    let same = a.samples.iter().zip(&b.samples).all(|(p, q)| p.x_m.to_bits() == q.x_m.to_bits() && p.v_m_per_s.to_bits() == q.v_m_per_s.to_bits());
    println!("bitwise identical repeat run: {same}");
    // Wall time for the finest baseline case.
    let base = SimConfig { dt_s: 1e-4, t_end_s: 2.0 };
    let t0 = std::time::Instant::now();
    let _ = rapier_run(&MassSpringDamper { mass_kg: 1.0, stiffness_n_per_m: 100.0, damping_n_s_per_m: 2.0, x0_m: 0.1, v0_m_per_s: 0.0 }, &base, 16, true);
    let tr = t0.elapsed();
    let t0 = std::time::Instant::now();
    let _ = run(&MassSpringDamper { mass_kg: 1.0, stiffness_n_per_m: 100.0, damping_n_s_per_m: 2.0, x0_m: 0.1, v0_m_per_s: 0.0 }, &base).unwrap();
    println!("20000 steps wall time: rapier {:?}, rk4 {:?}", tr, t0.elapsed());
}

fn report(label: &str, dt: f64, iters: usize, t: &Trajectory) {
    let e = compare_to_reference(t).unwrap();
    let norm = normalize(t);
    let rel = |name: &str, reference: Option<f64>| -> String {
        let got = norm.observations.iter().find(|o| o.name == name).map(|o| o.quantity.value);
        match (got, reference) {
            (Some(g), Some(r)) if r != 0.0 => format!("{:.2e}", ((g - r) / r).abs()),
            _ => "n/a".into(),
        }
    };
    let zeta = t.system.damping_ratio();
    let wn = t.system.natural_frequency_rad_per_s();
    let wd = t.system.damped_frequency_rad_per_s().unwrap();
    let logdec = 2.0 * std::f64::consts::PI * zeta / (1.0 - zeta * zeta).sqrt();
    let _ = wn;
    let interval = std::f64::consts::TAU / wd;
    println!(
        "{:<14}{:>9.0e}{:>7}{:>14.3e}{:>12}{:>12}",
        label, dt, iters, e.max_abs_x_m, rel("log_decrement", Some(logdec)), rel("peak_interval", Some(interval))
    );
}
