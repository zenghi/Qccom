//! Non-interactive drawings. The tour supplies the step, never a live session.
use super::Topic;
use crate::app::{draw_icon, Icon};
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, StrokeKind};

pub(super) fn draw(ui: &mut egui::Ui, topic: Topic, step: usize) {
    let width = ui.available_width().max(1.);
    let (r, _) = ui.allocate_exact_size(vec2(width, 136.), Sense::hover());
    if !ui.is_rect_visible(r) || !r.is_finite() || width < 120. {
        return;
    }
    let scene = Scene {
        p: ui.painter_at(r),
        origin: r.min,
        w: width,
        step: step.min(2),
    };
    scene.p.rect(r, R_CARD, BG0(), st(1., LINE()), StrokeKind::Inside);
    match topic {
        Topic::Serial => scene.serial(),
        Topic::Syntax => scene.syntax(),
        Topic::Recording => scene.recording(),
        Topic::Identity => scene.identity(),
        Topic::Wave => scene.wave(),
        Topic::Snapshot => scene.snapshot(),
        Topic::Mqtt => scene.mqtt(),
        Topic::Ble => scene.ble(),
        Topic::Network => scene.network(),
        Topic::Ssh => scene.ssh(),
        Topic::Code => scene.code(),
        Topic::Git => scene.git(),
        Topic::GitArchive => scene.git_workflow(
            ["COMMIT", "CONTENT", "SERIAL.C"],
            [
                ["HISTORY", "94AAE86", "FIX UART RX", "READ ONLY"],
                ["FIND TEXT", "RX_TIMEOUT_MS", "1 MATCH", "SRC/SERIAL.C : 2"],
                ["SERIAL.C   /   L2", "RX_TIMEOUT_MS 450", "LOCAL VALUE  600", "SNAPSHOT   450"],
            ],
        ),
        Topic::GitMatrix => scene.git_workflow(
            ["FIX COMMIT", "CUSTOMER/", "COPY TABLE"],
            [
                ["CHECK BRANCHES", "94AAE86", "FIX UART RX", "LOCAL + FETCHED"],
                ["CUSTOMER/", "ALPHA     ORIGINAL", "BETA      PATCH-ID", "EDGE      REVIEW"],
                ["NEEDS REVIEW", "CUSTOMER/EDGE", "1 BRANCH", "TABLE COPIED"],
            ],
        ),
        Topic::GitTrace => scene.git_workflow(
            ["SERIAL.C", "HISTORY", "DIFF / CODE"],
            [
                ["SERIAL.C    L11-22", "INT SERIAL_READ()", "IF (N <= 0)", "BREAK"],
                ["SERIAL_READ", "94AAE86   FIX RX", "1BB215A   ADD UART", "2 REVISIONS"],
                ["94AAE86   DIFF", "- IF (N == 0)", "+ IF (N <= 0)", "+ BREAK"],
            ],
        ),
        Topic::GitBits => scene.git_workflow(
            ["BIT", "OLD / NEW", "COPY BIT 3"],
            [
                ["GPIOA_MODER", "- 0X24", "+ 0X2C", "READ ONLY"],
                ["0X24  >  0X2C", "OLD    0010 0100", "NEW    0010 1100", "XOR    0000 1000"],
                ["BIT 3     0 > 1", "7 6 5 4 3 2 1 0", "0 0 1 0 1 1 0 0", "MASK    0X08"],
            ],
        ),
        Topic::GitSplit => scene.git_workflow(
            ["SOURCE", "TESTS", "STAGE 2"],
            [
                ["SERIAL.C    #1", "- TIMEOUT = 450", "+ TIMEOUT = 600", "1 HUNK SELECTED"],
                ["TEST_RX.C   #1", "+ CHECK_RX(600)", "DEBUG LOG   SKIP", "2 HUNKS SELECTED"],
                ["INDEX", "SERIAL.C     +1 -1", "TEST_RX.C    +1", "READY TO REVIEW"],
            ],
        ),
        Topic::GitStash => scene.git_workflow(
            ["STASH@{0}", "SERIAL.INI", "RESTORE"],
            [
                ["WORKTREE SNAPSHOT", "STASH@{0}   UART", "SERIAL.INI", "SERIAL.C"],
                ["SERIAL.INI", "+ TRACE_RX=1", "+ WINDOW_MS=8", "RESTORE 1 FILE"],
                ["CONFIRM  >  DONE", "SERIAL.INI    +2", "INDEX UNCHANGED", "STASH KEPT"],
            ],
        ),
        Topic::GitTrees => scene.git_workflow(
            ["BASE", "PREVIEW", "OPEN PROJECT"],
            [
                ["START FROM", "RELEASE/2.0", "94AAE86", "CURRENT    MAIN"],
                ["NEW WORKTREE", "../ORION-TEST", "LAB/UART-CHECK", "CREATE WORKTREE"],
                ["2 WINDOWS", "ORION       MAIN", "ORION-TEST", "LAB/UART-CHECK"],
            ],
        ),
        Topic::GitRecover => scene.git_workflow(
            ["SEARCH", "1BB215A", "RECOVER"],
            [
                ["REFLOG", "FIND   FIX/UART", "1BB215A  FIX RX", "94AAE86  MAIN"],
                ["BEFORE SWITCH", "1BB215A", "FIX RX TIMEOUT", "PREVIEW BRANCH"],
                ["NEW BRANCH", "RECOVER/RX", "1BB215A   FIX RX", "MAIN UNCHANGED"],
            ],
        ),
        Topic::Compare => scene.compare(),
        Topic::Circuit => scene.circuit(),
        Topic::Layout => scene.layout(),
        Topic::Look => scene.look(),
        Topic::Tools => scene.tools(),
    }
}

struct Scene {
    p: Painter,
    origin: Pos2,
    w: f32,
    step: usize,
}

impl Scene {
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        self.origin + vec2(x, y)
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.pt(x, y), vec2(w.max(0.), h))
    }
    fn line(&self, x: f32, y: f32, x2: f32, y2: f32, color: Color32) {
        self.p.line_segment([self.pt(x, y), self.pt(x2, y2)], st(1.3, color));
    }
    fn icon(&self, x: f32, y: f32, icon: Icon, color: Color32) {
        draw_icon(&self.p, Rect::from_center_size(self.pt(x, y), vec2(15., 15.)), icon, color);
    }
    fn dot(&self, x: f32, y: f32, color: Color32) {
        let c = self.pt(x, y);
        self.p.circle_filled(c, 7., BG0().lerp_to_gamma(color, 0.15));
        self.p.circle_filled(c, 3.5, color);
    }
    fn text(&self, x: f32, y: f32, w: f32, label: &str, color: Color32) {
        let width = w.min(self.w - x - 6.);
        if width < 8. {
            return;
        }
        let font = FontId::monospace(if self.w < 280. { 11. } else { 12.5 });
        let mut job = egui::text::LayoutJob::simple_singleline(label.into(), font, color);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        let g = self.p.layout_job(job);
        self.p.galley(self.pt(x, y - g.size().y * 0.5), g, color);
    }
    fn highlight(&self, x: f32, y: f32, w: f32, color: Color32) {
        self.p.rect_filled(self.rect(x, y - 12., w, 24.), 4., BG0().lerp_to_gamma(color, 0.13));
        self.p.rect_filled(self.rect(x, y - 7., 2.5, 14.), 1., color);
    }
    fn grid(&self, r: Rect) {
        for i in 0..=8 {
            self.p.vline(r.left() + i as f32 * r.width() / 8., r.y_range(), st(1., LINE()));
        }
        for i in 0..=4 {
            self.p.hline(r.x_range(), r.top() + i as f32 * r.height() / 4., st(1., LINE()));
        }
    }
    fn recording(&self) {
        let enabled = self.step > 0;
        let active = self.step == 2;
        self.icon(21., 22., Icon::Record, if active { ERR() } else { TEXT3() });
        self.text(40., 22., self.w - 110., "AUTO REC", TEXT());
        let x = self.w - 48.;
        self.p.rect_filled(self.rect(x, 13., 32., 18.), 9., if enabled { ACCENT() } else { LINE_HI() });
        self.p.circle_filled(self.pt(x + if enabled { 23. } else { 9. }, 22.), 6., BG0());
        self.line(12., 42., self.w - 12., 42., LINE());
        if self.step == 1 {
            self.highlight(11., 65., self.w - 22., ACCENT());
        }
        self.icon(24., 65., Icon::Folder, WARN());
        self.text(42., 65., self.w, if enabled { r"D:\UART\captures" } else { "..." }, TEXT());
        self.text(
            18.,
            102.,
            self.w,
            if active { "uart_COM3_20261219_102503_027.log" } else { "COM3   /   115200  8N1" },
            if active { OK() } else { TEXT2() },
        );
    }

    fn syntax(&self) {
        let c = if self.step == 2 { OK() } else { WARN() };
        self.icon(21., 20., Icon::Code, ACCENT());
        self.text(40., 20., self.w, "C / C++", TEXT());
        if self.step > 0 {
            self.text(self.w - 99., 20., 93., if self.step == 2 { "#57DFB6" } else { "PARAM" }, c);
        }
        self.line(12., 36., self.w - 12., 36., LINE());
        self.text(18., 55., self.w, "int sample(int", TEXT2());
        self.text(136., 55., self.w, "raw", c);
        self.text(163., 55., self.w, ") {", TEXT2());
        self.text(35., 81., self.w, "int value =", ACCENT());
        if self.step > 0 {
            self.highlight(126., 81., 41., c);
        }
        self.text(133., 81., self.w, "raw", c);
        self.text(165., 81., self.w, ";", TEXT());
        for (i, color) in [ACCENT(), VIOLET(), WARN(), OK(), ERR()].into_iter().enumerate() {
            let center = self.pt(32. + (self.w - 64.) * i as f32 / 4., 113.);
            self.p.circle_filled(center, 7., color);
            if self.step > 0 && color == c {
                self.p.circle_stroke(center, 10., st(1.3, color));
            }
        }
    }

    fn serial(&self) {
        let x = (self.w * 0.31).clamp(76., 116.);
        let on = self.step > 0;
        self.p.rect_filled(self.rect(6., 6., x, 124.), 5., BG1());
        if !on {
            self.highlight(10., 24., x - 8., ACCENT());
        }
        self.dot(22., 24., if on { OK() } else { TEXT3() });
        self.text(34., 24., x - 26., "COM3", TEXT());
        self.text(16., 54., x - 14., "115200", if on { TEXT2() } else { ACCENT() });
        self.text(16., 78., x - 14., "8N1", TEXT2());
        if self.step == 1 {
            self.highlight(10., 109., x - 8., OK());
        }
        self.icon(22., 109., Icon::Plug, if on { OK() } else { TEXT3() });
        self.text(37., 109., x - 30., "F5", TEXT2());
        let x = x + 20.;
        self.icon(x + 6., 23., Icon::Terminal, TEXT2());
        self.text(x + 23., 23., self.w - x - 30., if on { "UART  RX" } else { "UART  --" }, if on { OK() } else { TEXT3() });
        if self.step == 2 {
            self.text(x, 51., self.w, "TX   AT", VIOLET());
            self.text(x, 76., self.w, "RX   OK", OK());
            self.highlight(x - 5., 109., self.w - x - 4., ACCENT());
        } else if on {
            self.text(x, 51., self.w, "RX   READY", OK());
        } else if self.w - x > 108. {
            // Idle TX/RX paths remain open until the F5 step.
            let mid = (x + self.w - 12.) * 0.5;
            for (y, left, right, c) in [(49., "TX", "RX", VIOLET()), (71., "RX", "TX", ACCENT())] {
                self.text(x, y, 22., left, c);
                self.text(self.w - 33., y, 22., right, TEXT3());
                self.line(x + 25., y, mid - 10., y, LINE_HI());
                self.line(mid + 10., y, self.w - 42., y, LINE_HI());
                for end in [mid - 7., mid + 7.] {
                    self.p.circle_stroke(self.pt(end, y), 2.5, st(1.2, c));
                }
            }
        }
        self.line(x - 3., 91., self.w - 12., 91., LINE());
        self.text(x + 3., 109., self.w - x - 54., if self.step == 2 { "> AT" } else { "> _" }, TEXT());
        self.text(self.w - 51., 109., 42., "CRLF", ACCENT());
    }

    fn identity(&self) {
        let colors = [
            DEBUG(),
            ACCENT(),
            OK(),
            WARN(),
            ERR(),
            VIOLET(),
            DEBUG().lerp_to_gamma(VIOLET(), 0.6),
            ACCENT().lerp_to_gamma(OK(), 0.6),
        ];
        let group = colors[5];
        for (index, (name, tag)) in [("COM3", "115200"), ("MQTT", "lab/a")].into_iter().enumerate() {
            let x = 10. + index as f32 * (self.w - 12.) * 0.5;
            let w = self.w * 0.5 - 14.;
            let assigned = self.step > index;
            let color = if assigned { group } else { TEXT3() };
            if self.step.saturating_sub(1) == index {
                self.highlight(x, 24., w, ACCENT());
            }
            self.dot(x + 14., 24., color);
            self.text(x + 27., 24., w - 29., name, TEXT());
            self.text(x + 12., 51., w - 14., tag, TEXT2());
            self.text(x + 12., 74., w - 14., if assigned { "LAB A" } else { "--" }, color);
        }
        self.line(self.w * 0.5, 16., self.w * 0.5, 80., LINE());
        self.line(12., 91., self.w - 12., 91., LINE());
        self.icon(22., 111., if self.step == 0 { Icon::More } else { Icon::Palette }, TEXT2());
        for (i, c) in colors.into_iter().enumerate() {
            let center = self.pt(48. + (self.w - 70.) * i as f32 / 7., 111.);
            self.p.circle_filled(center, 6., c);
            if i == 5 && self.step > 0 {
                self.p.circle_stroke(center, 9., st(1.4, c));
            }
        }
    }

    fn wave(&self) {
        self.icon(21., 21., Icon::Pulse, ACCENT());
        self.text(38., 21., self.w - 95., ["CH1", "temp=25.3", "temp=25.3  1200 s"][self.step], TEXT());
        if self.step == 2 {
            self.icon(self.w - 52., 21., Icon::Save, OK());
            self.text(self.w - 38., 21., 32., "CSV", OK());
        }
        let r = self.rect(16., 42., self.w - 32., 76.);
        self.grid(r);
        let mut points = Vec::with_capacity(81);
        for i in 0..=80 {
            let x = i as f32 / 80.;
            let y = if self.step == 0 { 0.5 } else { 0.5 - 0.23 * (x * 13.).sin() - 0.09 * (x * 34.).cos() };
            points.push(r.min + vec2(x * r.width(), y * r.height()));
        }
        let at = points[56];
        self.p.add(Shape::line(points, st(2., ACCENT())));
        if self.step > 0 {
            self.p.vline(at.x, r.y_range(), st(1., VIOLET()));
            self.p.circle(at, 4., BG0(), st(2., VIOLET()));
        }
    }

    fn snapshot(&self) {
        if self.step < 2 {
            self.icon(22., 21., Icon::Terminal, ACCENT());
            self.text(40., 21., self.w - 85., "COM3  10:42:08", TEXT());
            self.icon(self.w - 22., 21., Icon::Bookmark, if self.step == 0 { ACCENT() } else { OK() });
            self.line(12., 39., self.w - 12., 39., LINE());
            let x = if self.step == 1 {
                self.p.rect_filled(self.rect(12., 48., 30., 73.), 5., BG0().lerp_to_gamma(VIOLET(), 0.13));
                self.text(23., 84., 18., "A", VIOLET());
                54.
            } else {
                18.
            };
            for (i, row) in ["AT+CSQ", "+CSQ: 27,99", "OK"].into_iter().enumerate() {
                self.text(x, 59. + 24. * i as f32, self.w, row, [TEXT2(), TEXT(), OK()][i]);
            }
        } else {
            let mid = self.w * 0.5;
            self.line(mid, 13., mid, 122., LINE());
            for (x, label, stamp, line, c) in [(10., "A  COM3", "10:42:08", "+CSQ: 27,99", ERR()), (mid + 10., "B  COM4", "10:43:16", "+CSQ: 19,99", OK())] {
                self.text(x + 8., 26., mid - 20., label, TEXT());
                self.text(x + 8., 54., mid - 26., stamp, TEXT3());
                self.highlight(x, 93., mid - 20., c);
                self.text(x + 8., 93., mid - 26., line, c);
            }
        }
    }

    fn mqtt(&self) {
        let x = 24.;
        self.dot(x, 21., OK());
        self.text(43., 21., self.w, "mqtt://lab:1883", if self.step == 0 { ACCENT() } else { TEXT() });
        self.line(x, 31., x, 110., LINE_HI());
        for (i, y, kind, msg, c) in [(1, 52., "SUB", "lab/#", VIOLET()), (2, 81., "PUB", "lab/a   25", ACCENT()), (2, 110., "RX ", "lab/a   25", OK())] {
            let color = if i <= self.step { c } else { TEXT3() };
            self.line(x, y, x + 12., y, LINE_HI());
            if self.step == i {
                self.highlight(42., y, self.w - 54., c);
            }
            self.text(52., y, 33., kind, color);
            self.text(94., y, self.w, if i <= self.step { msg } else { "--" }, if i <= self.step { TEXT() } else { TEXT3() });
        }
    }

    fn ble(&self) {
        if self.step == 2 {
            self.dot(22., 23., OK());
            self.text(40., 23., self.w, "Sensor A   GATT", TEXT());
            self.line(23., 35., 23., 84., LINE_HI());
            self.line(23., 57., 34., 57., LINE_HI());
            self.line(23., 84., 49., 84., LINE_HI());
            self.text(42., 57., self.w, "0x180F", VIOLET());
            self.text(57., 84., self.w, "0x2A19", ACCENT());
            self.highlight(47., 110., self.w - 60., OK());
            self.text(57., 110., self.w, "0x64  100%", OK());
            return;
        }
        self.icon(21., 21., if self.step == 0 { Icon::Search } else { Icon::Filter }, ACCENT());
        self.text(38., 21., self.w, if self.step == 0 { "BLE   RSSI" } else { "RSSI >= -70 dBm" }, TEXT());
        for (i, (name, strength)) in [("Sensor A", -43), ("Board B", -68), ("Beacon", -86)].into_iter().enumerate() {
            if self.step == 1 && strength < -70 {
                continue;
            }
            let y = 50. + i as f32 * 30.;
            let color = [OK(), ACCENT(), TEXT3()][i];
            for bar in 0..4 {
                let h = 4. + bar as f32 * 3.;
                self.p.rect_filled(self.rect(16. + bar as f32 * 5., y + 6. - h, 3., h), 1., if bar < 4 - i { color } else { LINE() });
            }
            self.text(48., y, self.w - 133., name, TEXT());
            self.text(self.w - 78., y, 72., &format!("{strength} dBm"), color);
        }
    }

    fn network(&self) {
        let mid = self.w * 0.5;
        let c = if self.step == 0 { TEXT3() } else { OK() };
        self.icon(24., 27., Icon::Terminal, ACCENT());
        self.text(42., 27., mid - 55., "TCP", TEXT());
        self.icon(self.w - 24., 27., Icon::Plug, VIOLET());
        self.text(self.w - 89., 27., 56., ":9000", TEXT());
        if self.w >= 230. {
            self.line(80., 27., self.w - 98., 27., c);
            self.dot(mid - 9., 27., c);
        }
        self.line(12., 48., self.w - 12., 48., LINE());
        if self.step < 2 {
            self.text(19., 72., self.w, "TCP client", TEXT2());
            if self.step == 1 {
                self.highlight(12., 105., self.w - 24., c);
            }
            self.text(20., 105., self.w, "192.0.2.10:9000", c);
        } else {
            self.text(19., 73., self.w, "TX   50 49 4E 47   PING", ACCENT());
            self.text(19., 105., self.w, "RX   50 4F 4E 47   PONG", OK());
        }
    }

    fn ssh(&self) {
        let mid = self.w * 0.5;
        for (i, name) in ["user@host", "dev@board"].into_iter().enumerate() {
            let x = 9. + i as f32 * mid;
            let on = i == self.step.min(1);
            if on {
                self.highlight(x, 23., mid - 18., ACCENT());
            }
            self.text(x + 9., 23., mid - 27., name, if on { TEXT() } else { TEXT3() });
        }
        self.line(12., 43., self.w - 12., 43., LINE());
        if self.step == 2 {
            self.icon(24., 69., Icon::Files, ACCENT());
            self.text(42., 69., self.w, "SFTP   /tmp/fw.bin", TEXT());
            self.p.rect_filled(self.rect(18., 98., self.w - 92., 5.), 2., LINE());
            self.p.rect_filled(self.rect(18., 98., (self.w - 92.) * 0.75, 5.), 2., OK());
            self.text(self.w - 58., 101., 47., "75%", OK());
        } else {
            self.text(18., 65., self.w, if self.step == 0 { "$ ssh user@host" } else { "$ uname -m" }, ACCENT());
            self.text(18., 90., self.w, if self.step == 0 { "Linux 6.1" } else { "aarch64" }, TEXT());
            self.text(18., 114., self.w, "$ _", TEXT2());
        }
    }

    fn code(&self) {
        if self.step == 0 {
            self.icon(22., 22., Icon::Search, ACCENT());
            self.text(43., 22., self.w, "F1   uart", TEXT());
            self.highlight(12., 56., self.w - 24., ACCENT());
            self.text(24., 56., self.w, "src/uart.c", TEXT());
            self.text(24., 83., self.w, "inc/uart.h", TEXT2());
            self.text(24., 110., self.w, "uart.c:41  uart_init()", TEXT3());
        } else {
            self.icon(22., 22., Icon::Code, VIOLET());
            self.text(40., 22., self.w, "src/uart.c", TEXT());
            self.text(18., 53., self.w, "41   void uart_init() {", VIOLET());
            self.highlight(11., 80., self.w - 22., if self.step == 1 { ACCENT() } else { OK() });
            self.text(18., 80., self.w, if self.step == 1 { "42   baud = 115200;" } else { "42       baud = 115200;" }, TEXT());
            self.text(18., 107., self.w, "43   }", TEXT2());
            if self.step == 2 {
                self.icon(self.w - 24., 22., Icon::Lines, OK());
            }
        }
    }

    fn git(&self) {
        let mid = (self.w * 0.43).clamp(94., 150.);
        self.line(23., 24., 23., 113., LINE_HI());
        self.line(23., 24., 40., 53., VIOLET());
        self.line(40., 53., 23., 83., VIOLET());
        for (i, name) in ["main", "7bf1", "94c2", "a036"].into_iter().enumerate() {
            let y = 24. + 29.5 * i as f32;
            let c = if i == 0 {
                ACCENT()
            } else if i == 2 || (i == 1 && self.step > 0) {
                VIOLET()
            } else {
                TEXT3()
            };
            self.dot(if i == 1 { 40. } else { 23. }, y, c);
            self.text(52., y, mid - 53., name, c);
        }
        self.line(mid, 12., mid, 124., LINE());
        let x = mid + 12.;
        self.icon(x + 6., 24., if self.step == 0 { Icon::Commit } else { Icon::Compare }, ACCENT());
        self.text(x + 24., 24., self.w, if self.step == 0 { "94c2" } else { "94c2..7bf1" }, TEXT());
        self.text(x, 56., self.w, "src/uart.c", if self.step == 2 { ACCENT() } else { TEXT2() });
        if self.step == 2 {
            self.text(x, 84., self.w, "- baud = 9600;", ERR());
            self.text(x, 109., self.w, "+ baud = 115200;", OK());
        } else {
            self.text(x, 85., self.w, if self.step == 0 { "fix: UART" } else { "inc/uart.h" }, TEXT2());
            self.text(x, 110., self.w, if self.step == 0 { "HEAD~1" } else { "+3   -2" }, OK());
        }
    }

    fn git_workflow(&self, labels: [&str; 3], states: [[&str; 4]; 3]) {
        let mid = (self.w * 0.4).clamp(90., 160.);
        self.line(mid, 10., mid, 126., LINE());
        for (i, label) in labels.into_iter().enumerate() {
            let y = 32. + i as f32 * 36.;
            let color = if i == self.step {
                self.highlight(6., y, mid - 12., ACCENT());
                ACCENT()
            } else if i < self.step {
                OK()
            } else {
                TEXT2()
            };
            self.dot(18., y, color);
            self.text(31., y, mid - 39., label, color);
        }
        let preview = states[self.step];
        let x = mid + 12.;
        self.icon(x + 7., 23., Icon::Branch, ACCENT());
        self.text(x + 22., 23., self.w, preview[0], ACCENT());
        self.line(x, 41., self.w - 10., 41., LINE());
        for (i, value) in preview[1..].iter().enumerate() {
            let color = if value.starts_with('-') {
                ERR()
            } else if i == 2 || value.starts_with('+') {
                OK()
            } else {
                TEXT()
            };
            self.text(x, 56. + i as f32 * 29., self.w, value, color);
        }
    }

    fn compare(&self) {
        let mid = self.w * 0.5;
        self.line(mid, 11., mid, 124., LINE());
        for (i, name) in ["A.ini", "B.ini"].into_iter().enumerate() {
            let x = 10. + mid * i as f32;
            let w = mid - 20.;
            let before = i == 0 && self.step < 2;
            let c = if before { ERR() } else { OK() };
            self.icon(x + 10., 23., Icon::Files, TEXT3());
            self.text(x + 27., 23., w - 27., name, TEXT());
            self.text(x + 7., 53., w - 7., "[uart]", TEXT2());
            if self.step > 0 {
                self.highlight(x, 80., w, c);
            }
            self.text(x + 7., 80., w - 7., if before { "baud=9600" } else { "baud=115200" }, if self.step > 0 { c } else { TEXT() });
            self.text(x + 7., 107., w - 7., "bits=8", TEXT3());
        }
        if self.step == 1 && self.w >= 260. {
            self.p.rect_filled(self.rect(mid - 15., 11., 30., 24.), 4., BG0());
            self.text(mid - 8., 22., 22., "F7", ACCENT());
        }
        if self.step == 2 {
            self.p.circle_filled(self.pt(mid, 80.), 9., BG0());
            self.icon(mid, 80., Icon::Back, OK());
        }
    }

    fn circuit(&self) {
        let w = self.w;
        let on = self.step > 0;
        let color = if on { ACCENT() } else { TEXT3() };
        self.icon(22., 19., Icon::Pulse, color);
        self.text(38., 19., w - 109., "C5  PWM  1 kHz", TEXT());
        if self.step == 2 {
            self.text(w - 85., 19., 33., "CH1", ACCENT());
            self.text(w - 44., 19., 33., "CH2", VIOLET());
        } else {
            self.dot(w - 58., 19., if on { OK() } else { TEXT3() });
            self.text(w - 41., 19., 32., "F5", TEXT2());
        }
        if self.step < 2 {
            let a = w * 0.14;
            let b = w * 0.46;
            let c = w * 0.80;
            self.line(a, 58., a, 70., color);
            self.p.circle(self.pt(a, 84.), 14., BG1(), st(1.5, color));
            self.p.add(Shape::line(
                vec![
                    self.pt(a - 9., 88.),
                    self.pt(a - 5., 88.),
                    self.pt(a - 5., 80.),
                    self.pt(a + 1., 80.),
                    self.pt(a + 1., 88.),
                    self.pt(a + 9., 88.),
                ],
                st(1.5, color),
            ));
            self.line(a, 58., b - 22., 58., color);
            self.p.rect(self.rect(b - 22., 53., 44., 10.), 1., BG2(), st(1.6, color), StrokeKind::Inside);
            self.text(b - 19., 42., 62., "10 kΩ", TEXT());
            self.line(b + 22., 58., c, 58., color);
            self.dot(c, 58., if on { VIOLET() } else { TEXT3() });
            self.line(c, 58., c, 80., color);
            for y in [80., 87.] {
                self.line(c - 11., y, c + 11., y, color);
            }
            self.text(c - 55., 84., 44., "1 µF", TEXT());
            self.line(c, 87., c, 112., color);
            self.line(c, 112., a, 112., color);
            self.line(a, 112., a, 98., color);
            self.line(b, 112., b, 118., TEXT3());
            for i in 0..3 {
                let half = 9. - 3. * i as f32;
                self.line(b - half, 118. + 3. * i as f32, b + half, 118. + 3. * i as f32, TEXT3());
            }
        } else {
            let r = self.rect(16., 41., w - 32., 78.);
            self.grid(r);
            // 30% PWM after settling through the example's 10 ms RC network.
            let mut pwm = vec![];
            let mut rc = vec![];
            for i in 0..5 {
                let x = r.left() + r.width() * i as f32 / 5.;
                let hi = x + r.width() * 0.06;
                let end = x + r.width() * 0.2;
                pwm.extend([pos2(x, r.top() + 6.), pos2(hi, r.top() + 6.), pos2(hi, r.bottom() - 6.), pos2(end, r.bottom() - 6.)]);
                rc.extend([pos2(x, r.bottom() - 25.), pos2(hi, r.bottom() - 26.4), pos2(end, r.bottom() - 25.)]);
            }
            self.p.add(Shape::line(pwm, st(1.7, ACCENT())));
            self.p.add(Shape::line(rc, st(2., VIOLET())));
            let x = r.left() + r.width() * 0.66;
            self.p.vline(x, r.y_range(), st(1., TEXT2()));
            self.p.circle(self.pt(x - self.origin.x, 92.6), 3., VIOLET(), st(1., BG0()));
        }
    }

    fn layout(&self) {
        self.p.rect_filled(self.rect(6., 6., 32., 124.), 5., BG2());
        for (i, icon) in [Icon::Plug, Icon::Code, Icon::Branch, Icon::Split].into_iter().enumerate() {
            let y = 24. + i as f32 * 29.;
            let active = if self.step == 2 { i == 3 } else { i == 1 };
            if active {
                self.highlight(9., y, 26., ACCENT());
            }
            self.icon(22., y, icon, if active { ACCENT() } else { TEXT2() });
        }
        let split = 45. + (self.w - 52.) * [1., 0.50, 0.40][self.step];
        self.text(51., 23., split - 56., "COM3", ACCENT());
        for i in 0..5 {
            let y = 43. + i as f32 * 16.;
            self.p.rect_filled(self.rect(51., y, 9., 4.), 2., if i == 1 { VIOLET() } else { OK() });
            self.p.rect_filled(self.rect(66., y, (split - 77.) * [0.65, 0.9, 0.72, 0.4, 0.84][i], 4.), 2., LINE_HI());
        }
        if self.step == 0 {
            self.p.rect(self.rect(41., 36., 90., 31.), 5., BG2(), st(1., LINE_HI()), StrokeKind::Inside);
            self.icon(56., 51., Icon::DockRight, ACCENT());
            self.text(72., 51., 52., "main.c", TEXT());
        } else {
            self.line(split, 12., split, 123., if self.step == 1 { ACCENT() } else { LINE_HI() });
            self.p.rect_filled(self.rect(split - 2., 56., 4., 24.), 2., ACCENT());
            self.icon(split + 19., 23., if self.step == 2 { Icon::Save } else { Icon::Code }, VIOLET());
            self.text(split + 35., 23., self.w, if self.step == 2 { "LAB A" } else { "main.c" }, TEXT());
            for i in 0..5 {
                let x = split + 15. + if i > 0 && i < 4 { 12. } else { 0. };
                let y = 43. + i as f32 * 16.;
                self.p.rect_filled(
                    self.rect(x, y, (self.w - x - 17.) * [0.72, 0.54, 0.30, 0.82, 0.22][i], 4.),
                    2.,
                    [VIOLET(), TEXT3(), DEBUG(), TEXT3(), VIOLET()][i],
                );
            }
        }
    }

    fn look(&self) {
        let w = (self.w - 42.) / 3.;
        if self.step == 0 {
            for (i, name) in ["amber", "celadon", "harbor"].into_iter().enumerate() {
                let p = sample(name).unwrap_or(pal());
                let x = 13. + i as f32 * (w + 8.);
                self.p.rect(
                    self.rect(x, 16., w, 104.),
                    6.,
                    p.bg1,
                    st(if i == 2 { 2. } else { 1. }, if i == 2 { ACCENT() } else { LINE_HI() }),
                    StrokeKind::Inside,
                );
                self.p.rect_filled(self.rect(x + 6., 23., w - 12., 58.), 3., p.bg0);
                for (j, c) in [p.accent, p.violet, p.ok].into_iter().enumerate() {
                    let y = 34. + j as f32 * 16.;
                    self.p.rect_filled(self.rect(x + 12., y, (w - 24.) * [0.83, 0.45, 0.64][j], 4.), 2., c);
                    self.p.circle_filled(self.pt(x + w * (j + 1) as f32 * 0.25, 99.), 4.5, c);
                }
            }
        } else if self.step == 1 {
            for (i, m) in [Material::Satin, Material::Brushed, Material::Aurora].into_iter().enumerate() {
                let x = 13. + i as f32 * (w + 8.);
                m.paint(&self.p, self.rect(x, 20., w, 96.), 7., BG2(), true);
                self.icon(x + w * 0.5, 52., [Icon::Palette, Icon::Lines, Icon::Pulse][i], TEXT());
                let mut job = egui::text::LayoutJob::simple_singleline(m.label().into(), FontId::proportional(12.), TEXT());
                job.wrap = egui::text::TextWrapping::truncate_at_width((w - 10.).max(1.));
                let g = self.p.layout_job(job);
                self.p.galley(self.pt(x + (w - g.size().x) * 0.5, 79.), g, TEXT());
            }
        } else {
            self.highlight(13., 25., 61., VIOLET());
            self.text(22., 25., 52., "const", VIOLET());
            self.text(77., 25., self.w, "int baud = 115200;", TEXT());
            self.text(22., 53., self.w, "uart_init(baud);", ACCENT());
            self.line(14., 74., self.w - 14., 74., LINE());
            for (i, c) in [ACCENT(), DEBUG(), OK(), VIOLET(), WARN(), ERR()].into_iter().enumerate() {
                let center = self.pt(30. + (self.w - 60.) * i as f32 / 5., 102.);
                self.p.circle_filled(center, 8., c);
                if i == 3 {
                    self.p.circle_stroke(center, 11., st(1.5, c));
                }
            }
        }
    }

    fn tools(&self) {
        self.icon(24., 24., Icon::Search, ACCENT());
        self.text(43., 24., self.w, "CRC", TEXT());
        self.line(13., 44., self.w - 13., 44., LINE());
        self.highlight(12., 69., self.w - 24., ACCENT());
        self.icon(27., 69., if self.step == 0 { Icon::Toolbox } else { Icon::Bookmark }, if self.step == 0 { TEXT2() } else { WARN() });
        self.text(47., 69., self.w - 94., "CRC-16", TEXT());
        self.icon(self.w - 27., 69., Icon::PopOut, ACCENT());
        if self.step == 2 {
            let x = (self.w * 0.30).min(120.);
            let w = self.w - x - 13.;
            self.p.rect(self.rect(x, 15., w, 107.), 6., BG1(), st(1.3, ACCENT()), StrokeKind::Inside);
            self.icon(x + 17., 34., Icon::PopOut, ACCENT());
            self.text(x + 34., 34., w - 42., "CRC-16/MODBUS", TEXT());
            self.line(x + 9., 51., self.w - 22., 51., LINE());
            self.text(x + 14., 72., w - 22., "123456789", TEXT2());
            self.text(x + 14., 100., w - 22., "0x4B37", OK());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_step_has_a_distinct_drawing_and_keeps_the_keyboard_free() {
        let ctx = egui::Context::default();
        crate::theme::load_fonts(&ctx);
        for width in [240., 300., 560.] {
            let viewport = Rect::from_min_size(Pos2::ZERO, vec2(width, 136.));
            for topic in super::super::TOPICS {
                let mut prev = Vec::new();
                for step in 0..3 {
                    let raw = egui::RawInput {
                        screen_rect: Some(viewport),
                        ..Default::default()
                    };
                    let frame = ctx.run(raw, |ctx| {
                        egui::CentralPanel::default().frame(egui::Frame::NONE).show(ctx, |ui| draw(ui, topic, step));
                    });
                    assert!(!ctx.wants_keyboard_input());
                    assert!(frame.shapes.len() > 2 && frame.shapes != prev, "{topic:?} / {step} / {width}");
                    for shape in &frame.shapes {
                        if let Shape::Text(text) = &shape.shape {
                            let label = Rect::from_min_size(text.pos, text.galley.size());
                            assert!(viewport.expand(1.).contains_rect(label), "{topic:?} / {step} / {width} / {label:?}");
                        }
                    }
                    prev = frame.shapes;
                }
            }
        }
    }
}
