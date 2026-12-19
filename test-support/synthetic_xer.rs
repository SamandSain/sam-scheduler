// Generator of invented large schedules for the large-schedule speed benchmark (r23-speed).
// No private file is read: every name, date and number comes from a seeded generator, so the same
// (activities, seed) always writes the same bytes. Written as an XER the importer reads.
//
// Shape (the benchmark's contract):
// - several WBS levels (root, 10 first-level nodes, 5 second-level nodes each, third-level leaves);
// - about 1.4 relationships per activity, all four types, lags and leads;
// - three work calendars (five-day with holidays, six-day, seven-day) and one resource calendar;
// - a quarter complete, a quarter in progress, the rest not started;
// - a resource assignment on half of the activities (60 resources).
use std::fmt::Write as _;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 { self.next() % n.max(1) }
}

const START: (i32, u32, u32) = (2026, 1, 5);

fn day_text(offset_days: i64, hhmm: &str) -> String {
    let d = chrono::NaiveDate::from_ymd_opt(START.0, START.1, START.2).unwrap() + chrono::Duration::days(offset_days);
    format!("{} {hhmm}", d.format("%Y-%m-%d"))
}

fn excel_serial(d: chrono::NaiveDate) -> i64 {
    (d - chrono::NaiveDate::from_ymd_opt(1899, 12, 30).unwrap()).num_days()
}

fn calendar_data(working_days: &[u8], holidays: bool) -> String {
    let mut s = String::from("(0||CalendarData()((0||DaysOfWeek()(");
    for d in 1..=7u8 {
        if working_days.contains(&d) {
            let _ = write!(s, "(0||{d}()((0||0(s|08:00|f|12:00)())(0||1(s|13:00|f|17:00)())))");
        } else {
            let _ = write!(s, "(0||{d}()())");
        }
    }
    s.push_str("))(0||Exceptions()(");
    if holidays {
        let mut k = 0;
        for year in 2026..=2034 {
            for (m, d) in [(1u32, 1u32), (7, 1), (9, 7), (12, 25), (12, 26), (4, 3), (5, 18), (11, 11)] {
                let date = chrono::NaiveDate::from_ymd_opt(year, m, d).unwrap();
                let _ = write!(s, "(0||{k}(d|{})())", excel_serial(date));
                k += 1;
            }
        }
    }
    s.push_str(")))");
    s
}

/// The XER text of an invented project of `activities` activities. Same arguments, same bytes.
pub fn synthetic_xer(activities: usize, seed: u64) -> String {
    let n = activities.max(10);
    let mut rng = Rng(seed ^ 0x5eed_0000_0000_0000);
    let mut o = String::with_capacity(n * 420);
    let cal = |id: i64, name: &str, kind: &str, proj: &str, private: &str, data: &str| {
        format!("%R\t{id}\tN\t{name}\t{proj}\t\t2026-01-01 00:00\t{kind}\t8\t40\t160\t2080\t{private}\t{data}\n")
    };
    o.push_str("ERMHDR\t22.12\t2026-01-05\tProject\tadmin\tBENCH\tdbxDatabaseNoName\tProject Management\tUSD\n");
    o.push_str("%T\tCURRTYPE\n%F\tcurr_id\tdecimal_digit_cnt\tcurr_symbol\tdecimal_symbol\tdigit_group_symbol\tpos_curr_fmt_type\tneg_curr_fmt_type\tcurr_type\tcurr_short_name\tgroup_digit_cnt\tbase_exch_rate\n%R\t1\t2\t$\t.\t,\t#1.1\t(#1.1)\tUS Dollar\tUSD\t3\t1\n");
    o.push_str("%T\tOBS\n%F\tobs_id\tparent_obs_id\tguid\tseq_num\tobs_name\tobs_descr\n%R\t540\t\t\t0\tEnterprise\tWhole enterprise\n");
    o.push_str("%T\tCALENDAR\n%F\tclndr_id\tdefault_flag\tclndr_name\tproj_id\tbase_clndr_id\tlast_chng_date\tclndr_type\tday_hr_cnt\tweek_hr_cnt\tmonth_hr_cnt\tyear_hr_cnt\trsrc_private\tclndr_data\n");
    o.push_str(&cal(100, "Five days with holidays", "CA_Base", "", "N", &calendar_data(&[2, 3, 4, 5, 6], true)));
    o.push_str(&cal(101, "Six days", "CA_Base", "", "N", &calendar_data(&[2, 3, 4, 5, 6, 7], true)));
    o.push_str(&cal(102, "Seven days", "CA_Base", "", "N", &calendar_data(&[1, 2, 3, 4, 5, 6, 7], false)));
    o.push_str(&cal(103, "Crew calendar", "CA_Rsrc", "", "Y", &calendar_data(&[2, 3, 4, 5, 6], true)));

    let resources = 60usize;
    o.push_str("%T\tRSRC\n%F\trsrc_id\tparent_rsrc_id\tclndr_id\trole_id\trsrc_seq_num\trsrc_name\trsrc_short_name\tactive_flag\tdef_qty_per_hr\tcost_qty_type\tot_factor\trsrc_type\tcurr_id\tauto_compute_act_flag\tdef_cost_qty_link_flag\tot_flag\ttimesheet_flag\tshift_id\tunit_id\temail_addr\toffice_phone\temployee_code\n");
    for r in 0..resources {
        let _ = writeln!(o, "%R\t{}\t\t103\t\t{r}\tCrew {}\tC{}\tY\t1\tQT_Hour\t1\tRT_Labor\t1\tY\tY\tN\tN\t\t\t\t\t", 300 + r, r + 1, r + 1);
    }

    let span_days = (n as i64 / 40).max(120) * 2; // calendar days the network is spread over
    let data_date = day_text(span_days / 2, "08:00");
    o.push_str("%T\tPROJECT\n%F\tproj_id\tfy_start_month_num\tallow_complete_flag\tproject_flag\trsrc_self_add_flag\tallow_neg_act_flag\tproj_short_name\tclndr_id\tplan_start_date\tplan_end_date\tscd_end_date\tlast_recalc_date\tcritical_path_type\tcritical_drtn_hr_cnt\tdef_duration_type\tdef_task_type\tdef_complete_pct_type\ttask_code_base\ttask_code_step\ttask_code_prefix\ttask_code_prefix_flag\tsum_base_proj_id\tadd_act_remain_flag\tact_this_per_link_flag\tdef_rate_type\tdef_qty_type\tcost_qty_recalc_flag\trsrc_multi_assign_flag\tloaded_scope_level\texport_flag\n");
    let _ = writeln!(o, "%R\t1000\t1\tY\tY\tY\tN\tBENCH-{n}\t100\t{}\t\t\t{data_date}\tCT_DrivPath\t0\tDT_FixedDUR2\tTT_Task\tCP_Drtn\t1000\t10\tA\tY\t\tN\tY\tCOST_PER_QTY\tQT_Hour\tN\tY\t7\tY", day_text(0, "08:00"));
    o.push_str("%T\tSCHEDOPTIONS\n%F\tschedoptions_id\tproj_id\tsched_outer_depend_type\tsched_open_critical_flag\tsched_lag_early_start_flag\tsched_retained_logic\tsched_setplantoforecast\tsched_float_type\tsched_calendar_on_relationship_lag\tsched_use_expect_end_flag\tsched_progress_override\tlevel_float_thrs_cnt\tlevel_outer_assign_flag\tlevel_outer_assign_priority\tlevel_over_alloc_pct\tlevel_within_float_flag\tlevel_keep_sched_date_flag\tlevel_all_rsrc_flag\tsched_use_project_end_date_for_float\tenable_multiple_longest_path_calc\tlimit_multiple_longest_path_calc\tmax_multiple_longest_path\tuse_total_float_multiple_longest_paths\tkey_activity_for_multiple_longest_paths\tLevelPriorityList\n");
    o.push_str("%R\t1\t1000\tSD_Both\tN\tY\tY\tN\tFT_FF\trcal_Predecessor\tY\tN\t0\tN\t\t0\tN\tY\tY\tY\tN\tY\t\tY\t\t\n");

    // WBS: root 200, 10 first-level, 5 second-level each, leaves under those.
    let leaves_wanted = (n / 40).max(10);
    let leaves_per_second = leaves_wanted.div_ceil(50).max(1);
    o.push_str("%T\tPROJWBS\n%F\twbs_id\tproj_id\tobs_id\tseq_num\test_wt\tproj_node_flag\tsum_data_flag\tstatus_code\twbs_short_name\twbs_name\tparent_wbs_id\n");
    let _ = writeln!(o, "%R\t200\t1000\t540\t0\t1\tY\tN\tWS_Open\tBENCH-{n}\tBenchmark project {n}\t");
    let mut next_wbs = 201i64;
    let mut leaves: Vec<i64> = Vec::new();
    for a in 0..10 {
        let first = next_wbs; next_wbs += 1;
        let _ = writeln!(o, "%R\t{first}\t1000\t540\t{a}\t1\tN\tY\tWS_Open\tL{a}\tArea {a}\t200");
        for b in 0..5 {
            let second = next_wbs; next_wbs += 1;
            let _ = writeln!(o, "%R\t{second}\t1000\t540\t{b}\t1\tN\tY\tWS_Open\tL{a}.{b}\tSection {a}.{b}\t{first}");
            for c in 0..leaves_per_second {
                let leaf = next_wbs; next_wbs += 1;
                let _ = writeln!(o, "%R\t{leaf}\t1000\t540\t{c}\t1\tN\tY\tWS_Open\tL{a}.{b}.{c}\tPackage {a}.{b}.{c}\t{second}");
                leaves.push(leaf);
            }
        }
    }

    // Activities. Index i is the order the logic runs in; complete first, then in progress, then not started.
    let complete_to = n / 4;
    let active_to = n / 2;
    let mut durations = vec![0i64; n];
    o.push_str("%T\tTASK\n%F\ttask_id\tproj_id\twbs_id\tclndr_id\tphys_complete_pct\trev_fdbk_flag\test_wt\tlock_plan_flag\tauto_compute_act_flag\tcomplete_pct_type\ttask_type\tduration_type\tstatus_code\ttask_code\ttask_name\trsrc_id\tremain_drtn_hr_cnt\tact_work_qty\tremain_work_qty\ttarget_work_qty\ttarget_drtn_hr_cnt\ttarget_equip_qty\tact_equip_qty\tremain_equip_qty\tcstr_date\tact_start_date\tact_end_date\texpect_end_date\tcstr_type\tpriority_type\tsuspend_date\tresume_date\tcstr_date2\tcstr_type2\n");
    for i in 0..n {
        let hours = [8i64, 16, 16, 24, 40, 40, 80, 120][rng.below(8) as usize];
        let milestone = rng.below(50) == 0;
        let hours = if milestone { 0 } else { hours };
        durations[i] = hours;
        let wbs = leaves[(i * leaves.len() / n).min(leaves.len() - 1)];
        let clndr = [100, 100, 100, 100, 101, 102][rng.below(6) as usize];
        let (status, pct, remain, start, end) = {
            let day = (i as i64) * span_days / n as i64;
            let sd = day_text(day, "08:00");
            let ed = day_text(day + hours / 8 + 1, "17:00");
            if i < complete_to {
                ("TK_Complete", "100", 0, sd, ed)
            } else if i < active_to {
                ("TK_Active", "50", hours / 2, sd, String::new())
            } else {
                ("TK_NotStart", "0", hours, String::new(), String::new())
            }
        };
        let kind = if milestone { "TT_Mile" } else { "TT_Task" };
        let _ = writeln!(
            o,
            "%R\t{}\t1000\t{wbs}\t{clndr}\t{pct}\tN\t1\tN\tN\tCP_Drtn\t{kind}\tDT_FixedDUR2\t{status}\tA{:06}\tWork item {}\t\t{remain}\t0\t0\t0\t{hours}\t0\t0\t0\t\t{start}\t{end}\t\t\tPT_Normal\t\t\t\t",
            1000 + i, 1000 + i * 10, i + 1
);
    }

    // Relationships: about 1.4 per activity, predecessors close behind in the run order.
    o.push_str("%T\tTASKPRED\n%F\ttask_pred_id\ttask_id\tpred_task_id\tproj_id\tpred_proj_id\tpred_type\tlag_hr_cnt\n");
    let mut pred_id = 5_000_000i64;
    for i in 1..n {
        let count = 1 + usize::from(rng.below(5) < 2); // 1.4 on average
        let mut chosen: Vec<usize> = Vec::new();
        for _ in 0..count {
            let back = 1 + rng.below(30).min(rng.below(30)) as usize; // close neighbours more often
            let p = i.saturating_sub(back);
            if chosen.contains(&p) { continue; }
            chosen.push(p);
            let kind = ["PR_FS", "PR_FS", "PR_FS", "PR_FS", "PR_FS", "PR_FS", "PR_SS", "PR_FF", "PR_SS", "PR_SF"][rng.below(10) as usize];
            let lag = [0i64, 0, 0, 0, 8, 16, -8, 24, 0, 40][rng.below(10) as usize];
            let _ = writeln!(o, "%R\t{pred_id}\t{}\t{}\t1000\t1000\t{kind}\t{lag}", 1000 + i, 1000 + p);
            pred_id += 1;
        }
    }

    // Resource assignments: every second activity (not milestones), 1 resource each.
    o.push_str("%T\tTASKRSRC\n%F\ttaskrsrc_id\ttask_id\tproj_id\tcost_qty_link_flag\trole_id\tacct_id\trsrc_id\tremain_qty\ttarget_qty\tremain_qty_per_hr\ttarget_lag_drtn_hr_cnt\ttarget_qty_per_hr\tact_ot_qty\tact_reg_qty\trelag_drtn_hr_cnt\tot_factor\tcost_per_qty\ttarget_cost\tact_reg_cost\tact_ot_cost\tremain_cost\tact_start_date\tact_end_date\trate_type\tact_this_per_cost\tact_this_per_qty\trsrc_type\tcost_per_qty_source_type\trollup_dates_flag\n");
    let mut tr = 9_000_000i64;
    for i in (0..n).step_by(2) {
        let hours = durations[i];
        if hours == 0 { continue; }
        let r = 300 + rng.below(resources as u64);
        let remain = if i < complete_to { 0 } else if i < active_to { hours / 2 } else { hours };
        let done = hours - remain;
        let _ = writeln!(o, "%R\t{tr}\t{}\t1000\tY\t\t\t{r}\t{remain}\t{hours}\t1\t0\t1\t0\t{done}\t0\t1\t80\t{}\t{}\t0\t{}\t\t\tCOST_PER_QTY\t0\t0\tRT_Labor\tST_Rsrc\tY",
            1000 + i, hours * 80, done * 80, remain * 80);
        tr += 1;
    }
    // The end line every whole XER has (a file without it is refused as cut off).
    o.push_str("%E\n");
    o
}
