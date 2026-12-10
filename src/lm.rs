//! Levenberg–Marquardt for problems with a block structure: a few global parameters shared by
//! every residual block, plus a small set of local parameters private to each block
//! (for calibration: the camera intrinsics are global, each board view has its own pose).
//!
//! The Jacobian is computed numerically, one block at a time, so the cost grows with
//! (globals + locals) × block size rather than with the full parameter count.

use nalgebra::{DMatrix, DVector};

pub trait BlockProblem {
    fn n_global(&self) -> usize;
    fn n_local(&self) -> usize;
    fn n_blocks(&self) -> usize;
    /// Write the residuals of `block` into `out` (cleared first). The count must not change
    /// between calls for the same block.
    fn residuals(&self, global: &[f64], local: &[f64], block: usize, out: &mut Vec<f64>);
}

pub struct LmOptions {
    pub max_iter: usize,
    /// Globals to hold fixed.
    pub fixed: Vec<usize>,
    /// Relative cost change below which the solver stops.
    pub tol: f64,
}

impl Default for LmOptions {
    fn default() -> Self {
        LmOptions { max_iter: 100, fixed: Vec::new(), tol: 1e-10 }
    }
}

pub struct LmReport {
    pub iterations: usize,
    pub initial_cost: f64,
    pub final_cost: f64,
    pub residual_count: usize,
}

fn total_cost<P: BlockProblem>(p: &P, g: &[f64], l: &[f64], buf: &mut Vec<f64>) -> (f64, usize) {
    let nl = p.n_local();
    let mut cost = 0.0;
    let mut n = 0;
    for b in 0..p.n_blocks() {
        p.residuals(g, &l[b * nl..(b + 1) * nl], b, buf);
        cost += buf.iter().map(|r| r * r).sum::<f64>();
        n += buf.len();
    }
    (cost, n)
}

fn step_size(x: f64) -> f64 {
    1e-6 * x.abs().max(1e-3)
}

/// Minimise the sum of squared residuals. `global` and `local` are updated in place.
pub fn solve<P: BlockProblem>(p: &P, global: &mut [f64], local: &mut [f64], opt: &LmOptions) -> LmReport {
    let ng = p.n_global();
    let nl = p.n_local();
    let nb = p.n_blocks();
    let n = ng + nl * nb;
    assert_eq!(global.len(), ng);
    assert_eq!(local.len(), nl * nb);

    let mut buf = Vec::new();
    let (mut cost, count) = total_cost(p, global, local, &mut buf);
    let initial_cost = cost;
    let mut lambda = -1.0;
    let mut iterations = 0;
    let mut r0 = Vec::new();
    let mut rp = Vec::new();

    for it in 0..opt.max_iter {
        iterations = it + 1;
        // Build JᵀJ and Jᵀr block by block.
        let mut jtj = DMatrix::<f64>::zeros(n, n);
        let mut jtr = DVector::<f64>::zeros(n);
        let mut g = global.to_vec();
        for b in 0..nb {
            let mut lb = local[b * nl..(b + 1) * nl].to_vec();
            p.residuals(&g, &lb, b, &mut r0);
            let m = r0.len();
            // columns: globals then this block's locals
            let mut cols: Vec<(usize, Vec<f64>)> = Vec::with_capacity(ng + nl);
            for k in 0..ng {
                if opt.fixed.contains(&k) {
                    continue;
                }
                let h = step_size(g[k]);
                let old = g[k];
                g[k] = old + h;
                p.residuals(&g, &lb, b, &mut rp);
                g[k] = old;
                cols.push((k, (0..m).map(|i| (rp[i] - r0[i]) / h).collect()));
            }
            for k in 0..nl {
                let h = step_size(lb[k]);
                let old = lb[k];
                lb[k] = old + h;
                p.residuals(&g, &lb, b, &mut rp);
                lb[k] = old;
                cols.push((ng + b * nl + k, (0..m).map(|i| (rp[i] - r0[i]) / h).collect()));
            }
            for (ia, (ka, ca)) in cols.iter().enumerate() {
                jtr[*ka] += ca.iter().zip(&r0).map(|(a, r)| a * r).sum::<f64>();
                for (kb, cb) in cols.iter().skip(ia) {
                    let v: f64 = ca.iter().zip(cb).map(|(a, b)| a * b).sum();
                    jtj[(*ka, *kb)] += v;
                    if ka != kb {
                        jtj[(*kb, *ka)] += v;
                    }
                }
            }
        }
        for &k in &opt.fixed {
            jtj[(k, k)] = 1.0;
            jtr[k] = 0.0;
        }
        if lambda < 0.0 {
            let maxd = (0..n).map(|i| jtj[(i, i)]).fold(0.0f64, f64::max);
            lambda = 1e-4 * maxd.max(1e-12);
        }

        // Try steps, raising lambda until the cost drops.
        let mut improved = false;
        for _ in 0..12 {
            let mut a = jtj.clone();
            for i in 0..n {
                a[(i, i)] += lambda * jtj[(i, i)].max(1e-9);
            }
            let Some(chol) = a.cholesky() else {
                lambda *= 10.0;
                continue;
            };
            let delta = chol.solve(&(-&jtr));
            let gn: Vec<f64> = (0..ng).map(|k| global[k] + delta[k]).collect();
            let ln: Vec<f64> = (0..nl * nb).map(|k| local[k] + delta[ng + k]).collect();
            let (c, _) = total_cost(p, &gn, &ln, &mut buf);
            if c.is_finite() && c < cost {
                let rel = (cost - c) / cost.max(1e-300);
                global.copy_from_slice(&gn);
                local.copy_from_slice(&ln);
                cost = c;
                lambda = (lambda / 3.0).max(1e-12);
                improved = true;
                if rel < opt.tol {
                    return LmReport { iterations, initial_cost, final_cost: cost, residual_count: count };
                }
                break;
            }
            lambda *= 10.0;
        }
        if !improved {
            break;
        }
    }
    LmReport { iterations, initial_cost, final_cost: cost, residual_count: count }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fit y = a * exp(b x) + c_k with a per-block offset c_k.
    struct Fit {
        data: Vec<Vec<(f64, f64)>>,
    }
    impl BlockProblem for Fit {
        fn n_global(&self) -> usize {
            2
        }
        fn n_local(&self) -> usize {
            1
        }
        fn n_blocks(&self) -> usize {
            self.data.len()
        }
        fn residuals(&self, g: &[f64], l: &[f64], b: usize, out: &mut Vec<f64>) {
            out.clear();
            for &(x, y) in &self.data[b] {
                out.push(g[0] * (g[1] * x).exp() + l[0] - y);
            }
        }
    }

    #[test]
    fn fits_exponential_with_offsets() {
        let offs = [0.5, -1.0, 2.0];
        let data = offs
            .iter()
            .map(|&c| (0..20).map(|i| (i as f64 * 0.1, 2.0 * (0.7 * i as f64 * 0.1).exp() + c)).collect())
            .collect();
        let p = Fit { data };
        let mut g = vec![1.0, 0.1];
        let mut l = vec![0.0; 3];
        let rep = solve(&p, &mut g, &mut l, &LmOptions::default());
        assert!(rep.final_cost < 1e-16, "{}", rep.final_cost);
        assert!((g[0] - 2.0).abs() < 1e-6 && (g[1] - 0.7).abs() < 1e-6);
        for (a, b) in l.iter().zip(offs) {
            assert!((a - b).abs() < 1e-6);
        }
    }
}
