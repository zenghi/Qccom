use super::*;

fn tips(hash: &str, branches: &[Branch]) -> Vec<Branch> {
    let mut tips: Vec<_> = branches.iter().filter(|b| b.hash == hash && b.kind != RefKind::Tag).cloned().collect();
    let upstreams: std::collections::HashSet<_> = tips.iter().filter(|b| b.kind == RefKind::Local).map(|b| b.upstream_ref.clone()).collect();
    tips.retain(|b| b.kind == RefKind::Local || !upstreams.contains(&b.refname));
    tips
}

pub(super) fn verify_tip(root: &Path, expected: &Branch, args: &[String]) -> Result<(), String> {
    let branches = git::branches(root)?;
    if branches
        .iter()
        .any(|b| b.refname == expected.refname && b.hash == expected.hash && git::switch_args_at_tip(b, &branches).0 == args)
    {
        Ok(())
    } else {
        Err(t("分支已更改，请重新选择提交。"))
    }
}

impl GitView {
    pub(super) fn checkout_error_panel(&mut self, ctx: &egui::Context) {
        let Some(message) = self.checkout_error.take() else { return };
        let overwrite = message.contains("would be overwritten by checkout") || message.contains("被检出操作覆盖") || message.contains("因为检出操作而被覆盖");
        let conflict = message.contains("resolve your current index first") || message.contains("先解决当前索引的冲突");
        let unsaved = message.contains(tr("请先保存未保存的文件"));
        let mut dismiss = false;
        let dialog = egui::Modal::new(egui::Id::new("git-checkout-error"))
            .frame(egui::Frame::popup(&ctx.style()).inner_margin(egui::Margin::same(16)).corner_radius(R_CARD))
            .show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 56.).clamp(160., 480.));
                ui.heading(t("切换分支失败"));
                ui.add_space(6.);
                egui::ScrollArea::vertical().max_height((ctx.screen_rect().height() * 0.48).min(300.)).show(ui, |ui| {
                    if overwrite {
                        ui.colored_label(WARN(), t("切换会覆盖本地文件，请先检查工作区更改。"));
                    }
                    ui.add(egui::Label::new(RichText::new(&message).monospace().color(TEXT2())).wrap().selectable(true));
                    // Never open an arbitrary path parsed out of Git's stderr.
                    if let Some(root) = self.root.as_ref().filter(|_| unsaved) {
                        for path in &self.unsaved {
                            let Ok(rel) = path.strip_prefix(root) else { continue };
                            if ui.link(format!("{} · {}", t("未保存"), rel.display())).clicked() {
                                self.events.push(GitEvt::OpenFile(path.clone(), 0));
                                dismiss = true;
                            }
                        }
                    }
                });
                ui.add_space(10.);
                ui.horizontal_wrapped(|ui| {
                    if (overwrite || conflict || self.dirty_count() > 0) && ui.button(t("工作区更改")).clicked() {
                        self.show_work();
                        self.diff = None;
                        self.file_sel = None;
                        self.load_status();
                        dismiss = true;
                    }
                    if ui.button(t("刷新仓库")).clicked() {
                        self.refresh();
                        dismiss = true;
                    }
                    if ui.button(t("复制错误")).clicked() {
                        ctx.copy_text(message.clone());
                        self.toast(t("已复制"), OK());
                    }
                    dismiss |= ui.button(t("关闭")).clicked();
                });
            });
        if !dismiss && !dialog.should_close() {
            self.checkout_error = Some(message);
        }
    }

    pub(super) fn request_history_checkout(&mut self, hash: String) {
        if self.busy.is_some() || self.ops.checking || self.confirm.is_some() {
            return;
        }
        self.history_choices.clear();
        self.busy = Some(t("正在读取分支…"));
        self.spawn(move |root| Msg::HistoryRefs(hash, git::branches(&root), git::status(&root).ok()));
    }

    pub(super) fn resolve_history_checkout(&mut self, hash: &str) {
        let choices = tips(hash, &self.branches);
        match choices.as_slice() {
            [] => {
                let short = &hash[..8.min(hash.len())];
                self.confirm = Some(Confirm {
                    input_armed: false,
                    history_tip: Some(HistoryTarget::Commit(hash.into())),
                    title: t("检出提交"),
                    body: tf("把工作区切换到提交 {}（分离头指针），适合查看或调试旧版本。之后可以在左侧双击任意分支切回去。", &[&short]),
                    ok: t("检出"),
                    args: git::detach_args(hash),
                    label: tf("检出 {}", &[&short]),
                });
            }
            [branch] => self.select_history_branch(branch),
            _ => self.history_choices = choices,
        }
    }

    fn select_history_branch(&mut self, branch: &Branch) {
        let (args, target) = git::switch_args_at_tip(branch, &self.branches);
        if self.branches.iter().any(|b| b.head && b.kind == RefKind::Local && b.name == target && b.hash == branch.hash) {
            self.toast(tf("当前分支：{}", &[&target]), OK());
        } else {
            self.ask_checkout_with_args(branch, (args, target), Some(branch.clone()));
        }
    }

    pub(super) fn history_choice_window(&mut self, ctx: &egui::Context) {
        if self.history_choices.is_empty() {
            return;
        }
        let mut cancel = false;
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::new("git-history-branches")).show(ctx, |ui| {
            ui.heading(t("选择要切换的分支"));
            egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                for branch in &self.history_choices {
                    let kind = if branch.kind == RefKind::Local { t("本地分支") } else { t("远程分支") };
                    if ui.button(format!("{kind} · {}", branch.name)).clicked() {
                        choice = Some(branch.clone());
                    }
                }
            });
            cancel = ui.button(t("取消")).clicked();
        });
        if modal.should_close() || cancel {
            self.history_choices.clear();
        } else if let Some(branch) = choice {
            self.history_choices.clear();
            self.select_history_branch(&branch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkout_error_dismissal_preserves_draft_without_retrying() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        let mut view = GitView::new(GitSettings::default(), ctx.clone());
        view.ops.msg = "draft".into();
        view.checkout_error = Some("error: local changes would be overwritten by checkout".into());
        let _ = ctx.run(Default::default(), |ctx| view.checkout_error_panel(ctx));
        assert!(view.checkout_error.is_some());
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let _ = ctx.run(input, |ctx| view.checkout_error_panel(ctx));
        assert!(view.checkout_error.is_none() && view.busy.is_none() && view.events.is_empty());
        assert_eq!(view.ops.msg, "draft");
    }

    #[test]
    fn choosing_a_dirty_tip_requires_a_separate_confirmation_gesture() {
        let key = |key, pressed, repeat| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat,
            modifiers: egui::Modifiers::NONE,
        };
        for (choose_key, confirm_key) in [(Key::Enter, Key::Enter), (Key::Space, Key::Escape)] {
            let ctx = egui::Context::default();
            crate::theme::load_fonts(&ctx);
            let mut view = GitView::new(GitSettings::default(), ctx.clone());
            view.branches = ["topic", "other"]
                .map(|name| Branch {
                    name: name.into(),
                    refname: format!("refs/heads/{name}"),
                    hash: "abc123".into(),
                    ..Default::default()
                })
                .into();
            view.status = Some(Arc::new(Status {
                files: vec![StatusFile { x: ' ', y: 'M', path: "notes".into() }],
                ..Default::default()
            }));
            view.resolve_history_checkout("abc123");
            let frame = |view: &mut GitView, events| {
                let _ = ctx.run(egui::RawInput { events, ..Default::default() }, |ctx| {
                    view.history_choice_window(ctx);
                    view.confirm_modal(ctx);
                });
            };
            frame(&mut view, vec![]);
            frame(&mut view, vec![key(Key::Tab, true, false), key(Key::Tab, false, false)]);
            frame(&mut view, vec![key(choose_key, true, false)]);
            assert!(view.history_choices.is_empty());
            assert!(view.confirm.is_some() && view.busy.is_none());
            frame(&mut view, vec![key(choose_key, true, true)]);
            frame(&mut view, vec![]);
            assert!(view.confirm.is_some() && view.busy.is_none());
            frame(&mut view, vec![key(choose_key, false, false)]);
            assert!(view.confirm.is_some() && view.busy.is_none());
            frame(&mut view, vec![key(confirm_key, true, false)]);
            assert!(view.confirm.is_none());
            assert_eq!(view.busy.is_some(), confirm_key == Key::Enter);
        }
    }

    #[test]
    fn history_checkout_respects_current_occupied_and_unknown_status() {
        let mut view = GitView::new(GitSettings::default(), egui::Context::default());
        let oid = "0123456789abcdef0123456789abcdef01234567";
        view.branches.push(Branch {
            head: true,
            name: "main".into(),
            refname: "refs/heads/main".into(),
            hash: oid.into(),
            ..Default::default()
        });
        view.resolve_history_checkout(oid);
        assert!(view.confirm.is_none() && view.busy.is_none());
        view.branches[0].head = false;
        view.branches[0].worktree = "/other-worktree".into();
        view.resolve_history_checkout(oid);
        assert_eq!(view.occupied_worktree.take().unwrap().1, "/other-worktree");
        view.branches[0].worktree.clear();
        view.resolve_history_checkout(oid);
        assert!(matches!(view.confirm.take().unwrap().history_tip, Some(HistoryTarget::Branch(_))));
        view.resolve_history_checkout("abcd");
        assert!(matches!(view.confirm.take().unwrap().history_tip, Some(HistoryTarget::Commit(_))));
        view.status = Some(Arc::new(Status {
            branch: String::new(),
            files: Vec::new(),
        }));
        view.resolve_history_checkout(oid);
        assert!(view.confirm.is_none() && view.busy.is_some());
    }

    #[test]
    fn history_tips_match_exact_oid_and_pair_only_declared_upstreams() {
        let branch = |kind, refname: &str, hash: &str, upstream: &str| Branch {
            kind,
            refname: refname.into(),
            hash: hash.into(),
            upstream_ref: upstream.into(),
            ..Default::default()
        };
        let refs = [
            branch(RefKind::Local, "refs/heads/main", "abc12345", "refs/remotes/origin/main"),
            branch(RefKind::Remote, "refs/remotes/origin/main", "abc12345", ""),
            branch(RefKind::Local, "refs/heads/feature", "abc12345", ""),
            branch(RefKind::Remote, "refs/remotes/fork/main", "abc12345", ""),
            branch(RefKind::Tag, "refs/tags/main", "abc12345", ""),
            branch(RefKind::Local, "refs/heads/older", "abc123456", ""),
        ];
        assert!(tips("abc1234", &refs).is_empty());
        assert_eq!(
            tips("abc12345", &refs).iter().map(|b| b.refname.as_str()).collect::<Vec<_>>(),
            ["refs/heads/main", "refs/heads/feature", "refs/remotes/fork/main"]
        );
        assert_eq!(tips("abc12345", &refs[1..2])[0].kind, RefKind::Remote);
        assert!(tips("abc12345", &refs[4..]).is_empty());
    }
}
