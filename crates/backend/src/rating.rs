//! The original's hidden MMR (Task 16, `docs/port/rating-research.md`): an Elo (default 1000) and an OpenSkill rating
//! (`mu` 25, `sigma` 8.333333, shown as `Ranking` = `mu - 3 sigma`), kept per account and updated after every counted
//! match. Never shown, as in the original (it went to the Unity Matchmaker's tickets and analytics only).
//!
//! The original's client (`DEC/MmrHelper.cs:22-44`) asked JustPlay's server (`rating/updateMMR`) with the players just
//! above and below it by kills (`strongerPlayer`, `weakerPlayer`) and the placement groups (`teams`); the maths ran
//! on that server and is not on disk. Here: an Elo update against those two neighbours and an OpenSkill
//! Plackett-Luce update over the groups, the reconstruction of `rating-research.md` §4 (**(inferred)** where marked).
use rusqlite::{params, OptionalExtension, Transaction};
use rusty1v1_protocol::api::PlayerResult;

/// `MmrHelper.DEFAULT_ELO`.
pub const DEFAULT_ELO: f64 = 1000.0;
/// `OpenSkillRatingData.Mu` / `.Sigma` (`DEC/OpenSkillRatingData.cs`): the OpenSkill library's defaults (25, 25/3).
pub const DEFAULT_MU: f64 = 25.0;
pub const DEFAULT_SIGMA: f64 = 8.333333;
/// **(inferred)** the classic Elo factor; the original's is on its server.
pub const ELO_K: f64 = 32.0;
/// OpenSkill's defaults (`beta = sigma0 / 2`, `kappa`) **(inferred)**: the defaults above are the library's, so its
/// other defaults are assumed too.
const BETA: f64 = 25.0 / 6.0;
const KAPPA: f64 = 0.0001;

pub const MIGRATIONS: &[(&str, &str)] = &[(
    "0401_ratings",
    "CREATE TABLE ratings (
        account INTEGER PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
        -- GeneralData.Elo and OpenSkillModel.RatingData; written by the game server only (on_match).
        elo     REAL NOT NULL,
        mu      REAL NOT NULL,
        sigma   REAL NOT NULL
    );",
)];

/// One account's hidden MMR (`PlayerMMR`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mmr {
    pub elo: f64,
    pub mu: f64,
    pub sigma: f64,
}

impl Default for Mmr {
    fn default() -> Self {
        Self {
            elo: DEFAULT_ELO,
            mu: DEFAULT_MU,
            sigma: DEFAULT_SIGMA,
        }
    }
}

impl Mmr {
    /// `OpenSkillModel.Ranking`: the library's `ordinal` (`mu - 3 sigma`); 0 at the defaults
    /// (`MmrHelper.DEFAULT_OPENSKILL_RANKING`).
    pub fn ranking(&self) -> f64 {
        self.mu - 3.0 * self.sigma
    }
}

/// The Elo expectation of `a` against `b`.
fn expected(a: f64, b: f64) -> f64 {
    1.0 / (1.0 + 10f64.powf((b - a) / 400.0))
}

/// `a`'s new Elo after losing to the player above it by kills and beating the one below **(inferred)**.
pub fn elo(a: f64, stronger: Option<f64>, weaker: Option<f64>) -> f64 {
    let mut d = 0.0;
    if let Some(s) = stronger {
        d += ELO_K * (0.0 - expected(a, s));
    }
    if let Some(w) = weaker {
        d += ELO_K * (1.0 - expected(a, w));
    }
    a + d
}

/// OpenSkill Plackett-Luce (Weng & Lin 2011, the `openskill` library's default model) over `teams` in placement
/// order (index 0 = first); players of one group share the rank. Returns every player's new (mu, sigma).
pub fn plackett_luce(teams: &[Vec<(f64, f64)>]) -> Vec<Vec<(f64, f64)>> {
    let n = teams.len();
    let team = |t: &Vec<(f64, f64)>| {
        (
            t.iter().map(|p| p.0).sum::<f64>(),
            t.iter().map(|p| p.1 * p.1).sum::<f64>(),
        )
    };
    let stats: Vec<(f64, f64)> = teams.iter().map(team).collect();
    let c = stats
        .iter()
        .map(|(_, s2)| s2 + BETA * BETA)
        .sum::<f64>()
        .sqrt();
    // Every group has its own rank: no ties between groups.
    let e: Vec<f64> = stats.iter().map(|(mu, _)| (mu / c).exp()).collect();
    // sum_q: teams ranked at or below q.
    let sum_q: Vec<f64> = (0..n).map(|q| e[q..].iter().sum()).collect();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (mut omega, mut delta) = (0.0, 0.0);
        for (q, sum) in sum_q.iter().enumerate().take(i + 1) {
            let quotient = e[i] / sum;
            omega += if q == i { 1.0 - quotient } else { -quotient };
            delta += quotient * (1.0 - quotient);
        }
        let s2 = stats[i].1;
        let gamma = s2.sqrt() / c;
        let omega = omega * s2 / c;
        let delta = delta * gamma * s2 / (c * c);
        out.push(
            teams[i]
                .iter()
                .map(|&(mu, sigma)| {
                    let share = sigma * sigma / s2;
                    let mu = mu + share * omega;
                    let sigma = sigma * (1.0 - share * delta).max(KAPPA).sqrt();
                    (mu, sigma)
                })
                .collect(),
        );
    }
    out
}

/// One account's stored MMR (the defaults if it has none yet).
pub fn load(tx: &Transaction, account: u64) -> rusqlite::Result<Mmr> {
    Ok(tx
        .query_row(
            "SELECT elo, mu, sigma FROM ratings WHERE account = ?1",
            [account],
            |r| {
                Ok(Mmr {
                    elo: r.get(0)?,
                    mu: r.get(1)?,
                    sigma: r.get(2)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

/// The new MMR of every player of a counted match, from everyone's MMR before it (`GameManager.PostGameUpdates`
/// → `MmrHelper.UpdateMMR`, `DEC/Assets/Scripts/GameManager.cs:855-880`): players without an account are left out
/// (`GetRankingUserId` → null); a player with nobody above or below it by kills is not updated (`return false`).
pub fn update(results: &[PlayerResult], before: &[Mmr]) -> Vec<Option<Mmr>> {
    // By kills, most first; ties keep the roster order (`OrderByDescending` is stable).
    let mut by_kills: Vec<usize> = (0..results.len()).collect();
    by_kills.sort_by(|&a, &b| results[b].kills.cmp(&results[a].kills));
    // Placement groups, best first (`EndGamePlayersSelector.SortAndGroupPlayers`).
    let mut places: Vec<u32> = results.iter().map(|r| r.placement).collect();
    places.sort_unstable();
    places.dedup();
    let groups: Vec<Vec<usize>> = places
        .iter()
        .map(|&p| {
            (0..results.len())
                .filter(|&i| results[i].placement == p)
                .collect()
        })
        .collect();
    let skill = plackett_luce(
        &groups
            .iter()
            .map(|g| g.iter().map(|&i| (before[i].mu, before[i].sigma)).collect())
            .collect::<Vec<_>>(),
    );
    let mut out = vec![None; results.len()];
    for (k, &i) in by_kills.iter().enumerate() {
        let stronger = k.checked_sub(1).map(|j| before[by_kills[j]].elo);
        let weaker = by_kills.get(k + 1).map(|&j| before[j].elo);
        if stronger.is_none() && weaker.is_none() {
            continue;
        }
        let (g, m) = groups
            .iter()
            .enumerate()
            .find_map(|(g, members)| members.iter().position(|&x| x == i).map(|m| (g, m)))
            .expect("every player has a placement");
        let (mu, sigma) = skill[g][m];
        out[i] = Some(Mmr {
            elo: elo(before[i].elo, stronger, weaker),
            mu,
            sigma,
        });
    }
    out
}

/// Writes the MMR changes of a counted match (in `Backend::record`'s transaction).
pub fn on_match(tx: &Transaction, results: &[PlayerResult]) -> rusqlite::Result<()> {
    let before = results
        .iter()
        .map(|r| load(tx, r.account))
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (r, m) in results.iter().zip(update(results, &before)) {
        if let Some(m) = m {
            tx.execute(
                "INSERT INTO ratings (account, elo, mu, sigma) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(account) DO UPDATE SET elo = ?2, mu = ?3, sigma = ?4",
                params![r.account, m.elo, m.mu, m.sigma],
            )?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-3
    }

    #[test]
    fn elo_against_the_neighbours_by_kills() {
        // Equal ratings expect 0.5: beating the one below gives +16, losing to the one above -16.
        assert!(close(elo(1000.0, None, Some(1000.0)), 1016.0));
        assert!(close(elo(1000.0, Some(1000.0), None), 984.0));
        assert!(close(elo(1000.0, Some(1000.0), Some(1000.0)), 1000.0));
        // 1200 vs 1000: E = 1 / (1 + 10^(-0.5)) = 0.75974; a win gives 32 * 0.24026 = +7.688.
        assert!(close(elo(1200.0, None, Some(1000.0)), 1207.688));
    }

    #[test]
    fn plackett_luce_of_a_duel_by_hand() {
        // Two fresh players: c = sqrt(2 (8.333333^2 + 4.166667^2)) = 13.176157; exp(mu/c) equal, so the winner's
        // quotient against everyone is 1/2 and against itself 1: omega = 1 - 1/2 = 0.5, delta = 0.25.
        // mu' = 25 + 69.444439 / 13.176157 * 0.5 = 27.635220;
        // sigma'^2 = 69.444439 * (1 - 0.25 * (8.333333 / 13.176157) * 69.444439 / 173.611) = 69.444439 * 0.936754.
        let r = plackett_luce(&[vec![(25.0, 8.333333)], vec![(25.0, 8.333333)]]);
        let (mu_w, s_w) = r[0][0];
        let (mu_l, s_l) = r[1][0];
        assert!(close(mu_w, 27.635220), "{mu_w}");
        // The loser: its quotient against the winner's group (q = 0) is 1/2, against itself (q = 1) 1:
        // omega = -0.5 + (1 - 1) = -0.5, delta = 0.25 + 0 → mu' = 25 - 2.635220.
        assert!(close(mu_l, 22.364780), "{mu_l}");
        assert!(close(s_w, (69.444439f64 * 0.936754).sqrt()), "{s_w}");
        assert!(close(s_l, s_w));
        // The ranking (ordinal) starts at 0 and the winner's rises.
        assert!(Mmr::default().ranking().abs() < 1e-5);
        assert!(mu_w - 3.0 * s_w > 0.0);
    }

    #[test]
    fn a_lone_player_is_not_updated_and_groups_share_a_place() {
        use rusty1v1_protocol::api::MatchResult;
        let row = |account, kills, placement| PlayerResult {
            account,
            result: MatchResult::Win,
            kills,
            deaths: 0,
            placement,
            places: 2,
            team_kills: 0,
            left: false,
            timed_out: false,
            champion: String::new(),
        };
        assert_eq!(update(&[row(1, 3, 1)], &[Mmr::default()]), vec![None]);
        // Two teams of two: team 1 (accounts 1, 2) first. Kills order: 1 (5), 3 (4), 2 (1), 4 (0).
        let rs = [row(1, 5, 1), row(2, 1, 1), row(3, 4, 2), row(4, 0, 2)];
        let out = update(&rs, &[Mmr::default(); 4]);
        let m: Vec<Mmr> = out.into_iter().map(Option::unwrap).collect();
        // Elo: 1 beat 3 (+16); 3 lost to 1, beat 2 (0); 2 lost to 3, beat 4 (0); 4 lost to 2 (-16).
        assert!(close(m[0].elo, 1016.0) && close(m[2].elo, 1000.0));
        assert!(close(m[1].elo, 1000.0) && close(m[3].elo, 984.0));
        // OpenSkill: teammates move alike; the winners up, the losers down.
        assert!(close(m[0].mu, m[1].mu) && m[0].mu > 25.0 && m[2].mu < 25.0);
    }
}
