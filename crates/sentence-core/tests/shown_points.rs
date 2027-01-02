//! Which points short sentences show, and which they must not, on the full
//! dictionary: one case or two per rule. First the と of an adverb (ゆっくりと
//! 歩く), told from one that joins or quotes.
//!
//! ```sh
//! JMDICT_BIN=~/.cache/yomeru-sentence/jmdict-full.bin cargo test --release \
//!     -p sentence-core --test shown_points -- --ignored
//! ```

#![allow(clippy::unwrap_used)]

use grammar_core::PointId;

/// A sentence, and the point its first と shows, if any.
const READ: &[(&str, Option<PointId>)] = &[
    ("ゆっくりと歩いた。", Some(PointId::ToAdverb)),
    ("英語をペラペラと話す。", Some(PointId::ToAdverb)),
    ("彼は堂々と話した。", Some(PointId::ToAdverb)),
    ("犬がワンワンと吠えた。", Some(PointId::ToAdverb)),
    ("意外と簡単だった。", Some(PointId::ToAdverb)),
    // Before a verb of saying too, unless quoted.
    ("はっきりと言ってください。", Some(PointId::ToAdverb)),
    // Not the longer と見える "it seems", と並んで "along with", とは.
    ("富士山がはっきりと見える。", Some(PointId::ToAdverb)),
    ("靴がずらりと並んでいた。", Some(PointId::ToAdverb)),
    ("はっきりとは知らない。", Some(PointId::ToAdverb)),
    // Nor とする "suppose".
    ("堂々とした態度。", Some(PointId::ToAdverb)),
    ("広々とした庭。", Some(PointId::ToAdverb)),
    ("葉が青々としている。", Some(PointId::ToAdverb)),
    ("雨の場合は中止とする。", Some(PointId::ToSuru)),
    ("彼が来るとする。", Some(PointId::ToSuru)),
    ("ほっとした。", None),
    ("「ゆっくり」と言った。", Some(PointId::ToQuote)),
    ("友達と話す。", Some(PointId::ToParticle)),
    // A noun before it is an adverb.
    ("自然と人間。", Some(PointId::ToParticle)),
    // とは: surprise after a clause or at the end, a noun's と and は else.
    ("君に会うとは！", Some(PointId::ToWaSurprise)),
    ("彼女とは気が合わない。", Some(PointId::ToParticle)),
    ("「真夏日」とは何ですか。", Some(PointId::ToQuote)),
    ("近いとはいえ、歩くと三十分だ。", Some(PointId::ToWaIe)),
    ("正しいとはいえない。", Some(PointId::ToQuote)),
    // The と of the word itself.
    ("ちゃんと食べて。", None),
    ("ずっと待っていた。", None),
];

/// A sentence, and whether it shows を〜とする "take A as B".
const TAKEN_AS: &[(&str, bool)] = &[
    ("会社を転々とした。", false),
    ("彼を友達とする。", true),
    ("優勝を目標として練習する。", true),
    ("略称を「中道」とする。", true),
    // A claim.
    ("会談を「有意義だった」とした。", false),
    ("写真展を開催中としている。", false),
    ("彼の批判を偽善であるとして退けた。", false),
];

/// A sentence, a point, and whether it shows.
const SHOWS: &[(&str, PointId, bool)] = &[
    ("傘を持っていく。", PointId::TeIku, true),
    ("傘をもっていく。", PointId::WoMotte, false),
    ("水を持ってきた。", PointId::TeKuru, true),
    ("夏がやってきた。", PointId::TeKuru, false),
    ("本を持って来てくれた。", PointId::TeKureru, true),
    ("戻ってくればうれしい。", PointId::TeKureru, false),
    ("犬を連れてって。", PointId::TeIku, true),
    ("犬を連れてって。", PointId::TeIru, false),
    ("傘を持っていってください。", PointId::TeIru, false),
    ("泳いでもよい。", PointId::TeMoIi, true),
    ("利用してもよい。", PointId::TeMoIi, true),
    ("何と言ってよいかわからない。", PointId::TeMoIi, true),
    ("外出してよろしい。", PointId::TeMoIi, true),
    ("読んでいいよ。", PointId::TeMoIi, true),
    ("行かなくてよい。", PointId::NakuteMoIi, true),
    ("こじらせなくて良かった。", PointId::NakuteMoIi, false),
    ("歩いてよく考えた。", PointId::TeMoIi, false),
    ("安くてよい店だ。", PointId::TeMoIi, false),
    ("駅でよい人に会った。", PointId::TeMoIi, false),
    ("とても良い人だ。", PointId::TeMoIi, false),
    // ように: "it seems", "looks like", "just as", or "so that".
    (
        "彼の説明には問題があるように思われる。",
        PointId::YouDa,
        true,
    ),
    (
        "彼の説明には問題があるように思われる。",
        PointId::YouNiPurpose,
        false,
    ),
    ("避けたように思った。", PointId::YouDa, true),
    ("良くなるようには思えない。", PointId::YouDa, true),
    ("恋をしているように聞こえますか。", PointId::YouDa, true),
    ("そのように思う。", PointId::YouDa, false),
    (
        "忘れないように思い出させてください。",
        PointId::YouNiPurpose,
        true,
    ),
    (
        "後ろの人にも聞こえるように話す。",
        PointId::YouNiPurpose,
        true,
    ),
    (
        "風邪を引かないように気をつけて。",
        PointId::YouNiPurpose,
        true,
    ),
    ("楽しんでいるようにみえる。", PointId::NiMieru, true),
    ("喜んで来るようには見えない。", PointId::NiMieru, true),
    (
        "魚に水が必要なように、我々には空気が必要だ。",
        PointId::NoYouNa,
        true,
    ),
    (
        "魚に水が必要なように、我々には空気が必要だ。",
        PointId::YouNiPurpose,
        false,
    ),
    ("自分のやりたいようにやる。", PointId::NoYouNa, true),
    ("同じようにしてください。", PointId::YouNiSuru, false),
    ("同じようにしてください。", PointId::TeKudasai, true),
    ("同じように見えます。", PointId::Volitional, false),
    (
        "あなたにも同じようなことができますか。",
        PointId::NoYouNa,
        true,
    ),
    ("遅れないようにしてください。", PointId::YouNiSuru, true),
    // 一杯: "one cup" or "full".
    ("お茶を一杯いかが。", PointId::Ippai, false),
    ("駅前で一杯どう？", PointId::Ippai, false),
    ("ビールが一杯飲みたい。", PointId::Ippai, false),
    ("もういっぱいビールをください。", PointId::Ippai, false),
    ("もういっぱいです。", PointId::Ippai, true),
    ("星が一杯見えた。", PointId::Ippai, true),
    ("公園は人で一杯だ。", PointId::Ippai, true),
    ("腹一杯食べた。", PointId::Ippai, true),
    // ものだ: "is a thing", or how things are and were.
    ("あの鞄は私のものです。", PointId::MonoDa, false),
    ("あの鞄は私のものです。", PointId::Desu, true),
    ("人生は夢のようなものだ。", PointId::MonoDa, false),
    ("その地震は恐ろしいものでした。", PointId::MonoDa, false),
    ("その地震は恐ろしいものでした。", PointId::MonoDakara, false),
    (
        "彼の説明は満足のいくものではなかった。",
        PointId::MonoDa,
        false,
    ),
    ("そんなことを言うものではない。", PointId::MonoDa, true),
    ("子供は親の言うことを聞くものだ。", PointId::MonoDa, true),
    ("この時計は父が買ったものだ。", PointId::TaMonoDa, false),
    ("その頃はよく泳いだものだ。", PointId::TaMonoDa, true),
    ("その店には毎日通ったものだ。", PointId::TaMonoDa, true),
    ("若い頃は毎晩飲んだものです。", PointId::TaMonoDa, true),
    (
        "このＣＤは彼女のものだから、返して。",
        PointId::MonoDakara,
        false,
    ),
    (
        "道が混んでいたものですから、遅れました。",
        PointId::MonoDakara,
        true,
    ),
    // で before a word opening on す isn't です.
    ("これですべてだ。", PointId::DeParticle, true),
    ("学校ですべて決めた。", PointId::Desu, false),
    ("学校ですべて決めた。", PointId::DeParticle, true),
    ("東京ですし、大阪です。", PointId::Desu, true),
    // これで and おかげで take no する: これ|でした.
    ("これでした。", PointId::KoSoADo, true),
    ("皆様のおかげでした。", PointId::OkageDe, true),
    // これで is これ and で, それで "so" and そこで "then" are one word.
    ("これで間に合いますか。", PointId::KoSoADo, true),
    ("これで間に合いますか。", PointId::DeParticle, true),
    (
        "寝坊した。それで、バスに乗り遅れた。",
        PointId::Sorede,
        true,
    ),
    (
        "寝坊した。それで、バスに乗り遅れた。",
        PointId::DeParticle,
        false,
    ),
    (
        "彼は上京し、そこで彼女と結婚した。",
        PointId::DeParticle,
        false,
    ),
    // た, also where a longer point (に応じて, 上げる) was ruled out, but not
    // in とした "being".
    ("招待に応じた。", PointId::TaForm, true),
    ("石を拾い上げた。", PointId::TaForm, true),
    ("彼がしたことだ。", PointId::TaForm, true),
    ("聞いたところによると、彼は来る。", PointId::TaForm, true),
    (
        "聞いたところによると、彼は来る。",
        PointId::TaTokoroDiscovery,
        false,
    ),
    ("聞いたところでは、彼は来る。", PointId::TaTokoroDe, false),
    (
        "今から急いだところで、間に合わない。",
        PointId::TaTokoroDe,
        true,
    ),
    ("出港の準備をはじめた。", PointId::TaForm, true),
    ("頬が赤くなりはじめた。", PointId::TaForm, false),
    ("堂々とした顔つき。", PointId::TaForm, false),
    ("行ったことがある。", PointId::TaForm, false),
    // ことに: a feeling about what follows, else こと and に.
    ("驚いたことに、彼は勝った。", PointId::KotoNiEmotion, true),
    (
        "がっかりしたことに、彼は負けた。",
        PointId::KotoNiEmotion,
        true,
    ),
    (
        "不思議なことに、ドアが開いた。",
        PointId::KotoNiEmotion,
        true,
    ),
    ("彼女が現れたことに驚いた。", PointId::KotoNiEmotion, false),
    ("彼女が現れたことに驚いた。", PointId::KotoNominalizer, true),
    ("知らないことに対して怒る。", PointId::NiParticle, false),
    ("そんなことに興味はない。", PointId::KotoNominalizer, false),
    // ことで: "by, because of", not what one is known for.
    ("腰を痛めたことで断念した。", PointId::KotoDe, true),
    ("映画に携わったことで知られる。", PointId::KotoDe, false),
    // とも: と and も where it quotes or becomes, not "both" or "even if".
    ("「延期する」とも述べた。", PointId::MoParticle, true),
    ("前哨戦とも見なされている。", PointId::ToQuote, true),
    ("受け皿会社ともなっていた。", PointId::MoParticle, true),
    ("彼とも話した。", PointId::ToQuote, false),
    ("ちらりとも見ない。", PointId::ToQuote, false),
    ("二人とも言った。", PointId::MoParticle, false),
    ("両者とも述べた。", PointId::MoParticle, false),
    ("どこへ行こうとも忘れない。", PointId::MoParticle, false),
    ("両親は２人ともなくなっている。", PointId::ToMoNaku, false),
    // で: a noun's particle, or a て-form's.
    ("自転車で来た。", PointId::TeKuru, false),
    ("自転車で来た。", PointId::DeParticle, true),
    ("すべて１人でやった。", PointId::TeYaru, false),
    ("ロックでください。", PointId::TeKudasai, false),
    ("飛んで来た。", PointId::TeKuru, true),
    ("本を読んでやった。", PointId::TeYaru, true),
    ("もう思わんでくれ。", PointId::TeKureru, true),
    ("元通りにできなかった。", PointId::NiSuru, false),
    ("それを元通りにできなかった。", PointId::NiSuru, true),
    ("東京にできた店。", PointId::NiSuru, false),
    // Verbs and words that only look like a point.
    ("リストに目を通した。", PointId::WoTooshite, false),
    ("友達を通して会った。", PointId::WoTooshite, true),
    ("雪崩で道路がふさがった。", PointId::Garu, false),
    ("元気がなかった。", PointId::Garu, false),
    ("彼は蛇を怖がった。", PointId::Garu, true),
    ("光を投げかけた。", PointId::Kakeru, false),
    ("光を投げかけた。", PointId::TaForm, true),
    ("彼は死にかけている。", PointId::Kakeru, true),
    ("組織を強化した。", PointId::KaSuru, false),
    ("組織を強化した。", PointId::TaForm, true),
    ("小説が映画化された。", PointId::KaSuru, true),
    ("自分に合った仕事を探す。", PointId::NiAwasete, true),
    // かかる: what something takes, in time or money.
    ("時間がずいぶんかかった。", PointId::Kakaru, true),
    ("駅まで一時間ほどかかる。", PointId::Kakaru, true),
    ("午後全部かかった。", PointId::Kakaru, true),
    ("ひどい病気にかかった。", PointId::Kakaru, false),
    ("ひどい病気にかかった。", PointId::KaiDai, false),
    ("ひどい病気にかかった。", PointId::TaForm, true),
    ("彼から電話がかかってきた。", PointId::Kakaru, false),
    ("新しい本に取りかかる。", PointId::Kakaru, false),
    ("どこへ行くんだい。", PointId::KaiDai, true),
    // に: the particle a longer pattern looks like it holds.
    (
        "私は遅くまで起きているのに慣れている。",
        PointId::Noni,
        false,
    ),
    (
        "私は遅くまで起きているのに慣れている。",
        PointId::NiParticle,
        true,
    ),
    ("警官がすぐに到着したのには驚いた。", PointId::Noni, false),
    ("薬を飲んだのに、まだ痛い。", PointId::Noni, true),
    ("パンを切るのに使います。", PointId::NoniPurpose, true),
    ("机のところにいる。", PointId::TokoroNi, false),
    ("机のところにいる。", PointId::NiParticle, true),
    ("岡を越えたところに住む。", PointId::TokoroNi, false),
    (
        "寝ようとしたところに、電話がかかってきた。",
        PointId::TokoroNi,
        true,
    ),
    ("帰ってきたところへ、兄が来た。", PointId::TokoroNi, true),
    ("ちょうどいいところに来たね。", PointId::TokoroNi, true),
    ("彼は風邪にかかっている。", PointId::NiKakatteIru, false),
    ("合格は練習にかかっている。", PointId::NiKakatteIru, true),
    ("上衣を身につけていた。", PointId::NiTsuke, false),
    ("写真を見るにつけ、昔を思い出す。", PointId::NiTsuke, true),
    ("横綱の後ろにつき、送り倒した。", PointId::NiTsuki, false),
    ("一人につき五百円です。", PointId::NiTsuki, true),
    ("一般住宅にたてこもる。", PointId::NiTaru, false),
    ("彼は信頼に足る人物だ。", PointId::NiTaru, true),
    ("ノブを前に動かす。", PointId::MaeNi, false),
    ("食べる前に手を洗う。", PointId::MaeNi, true),
    ("人間だけに論理がある。", PointId::NiParticle, true),
    ("危険に直面しても落ち着いていた。", PointId::KuAdverb, false),
    (
        "危険に直面しても落ち着いていた。",
        PointId::NiParticle,
        true,
    ),
    ("この男は罪に問われた。", PointId::KuAdverb, false),
    ("住民の反対に直面している。", PointId::KuAdverb, false),
    ("疑問に思っている。", PointId::KuAdverb, false),
    ("簡単に問題を解いた。", PointId::KuAdverb, true),
    ("平和に暮らしたい。", PointId::KuAdverb, true),
    ("不思議に思った。", PointId::KuAdverb, true),
    ("親の親切に対して感謝する。", PointId::NiParticle, false),
    ("放送停止はそれに先駆けるものだ。", PointId::Soreni, false),
    (
        "放送停止はそれに先駆けるものだ。",
        PointId::NiParticle,
        true,
    ),
    ("彼はそれに従った。", PointId::Soreni, false),
    ("今日は寒い。それに、雨だ。", PointId::Soreni, true),
    ("卵と牛乳、それにパンを買った。", PointId::Soreni, true),
    ("誰にでも長所がある。", PointId::Demo, true),
    ("誰にでも長所がある。", PointId::MoParticle, false),
    ("今日は寒い。それにもう遅い。", PointId::Soreni, true),
    ("この店は安い。それにはるかに近い。", PointId::Soreni, true),
    ("一人前につき五百円です。", PointId::NiTsuki, true),
    ("一席につき千円です。", PointId::NiTsuki, true),
    ("何事につけ、彼は慎重だ。", PointId::NiTsuke, true),
    ("こんなに面白いのに興味がない。", PointId::Noni, true),
    ("食べたのに飽きない。", PointId::Noni, true),
    ("痩せるのに我慢が必要だ。", PointId::NoniPurpose, true),
    (
        "その町を見て回るのに興味をもった。",
        PointId::NoniPurpose,
        false,
    ),
    ("危ないところを助けてもらった。", PointId::TokoroNi, true),
    (
        "よくあることだが、彼は遅れた。",
        PointId::KotoDaAdvice,
        false,
    ),
    ("早く寝ることだ。", PointId::KotoDaAdvice, true),
    ("来年完成する予定だが、遅れている。", PointId::Yotei, true),
    ("参加者は2頭のみとなる。", PointId::ToNaru, true),
    ("「問題はない」としながら認めた。", PointId::Nagara, true),
    (
        "高校卒業後には、ホテルで修業した。",
        PointId::NiParticle,
        true,
    ),
    ("考えることは出来ない。", PointId::KotoGaDekiru, true),
    ("泳ぐ事も出来ます。", PointId::KotoGaDekiru, true),
    // でも: "even", "or something", "but", not a place's で and も.
    ("日本でも、タクシーは走る。", PointId::Demo, false),
    ("女性の中でもきれいだ。", PointId::Demo, false),
    ("本を書いたことでも知られている。", PointId::Demo, false),
    ("どこの国でも同じだ。", PointId::Demo, true),
    ("自分でも信じられない。", PointId::Demo, true),
    ("子供でもできる。", PointId::Demo, true),
    ("子どもでもその名前を知っている。", PointId::Demo, true),
    ("集会でも勝ち名乗りを挙げた。", PointId::Demo, false),
    ("年上の人でも言いたいことを言う。", PointId::Demo, true),
    ("どんな生徒でもこの問題が解けます。", PointId::Demo, true),
    ("私は今でも彼女の名前を覚えている。", PointId::Demo, true),
    ("今でもここに住んでいる。", PointId::Demo, true),
    ("中でも、彼は速い。", PointId::Demo, true),
];

#[test]
#[ignore = "needs JMDICT_BIN"]
fn sentences_show_their_points_and_no_others() {
    let dict = sentence_testkit::load_dicts().unwrap();
    let analyzer = sentence_core::Analyzer::new(&dict);
    for &(sentence, expected) in READ {
        let at = sentence.chars().position(|c| c == 'と').unwrap();
        let read = analyzer
            .analyze(sentence)
            .grammar
            .iter()
            .find(|m| m.start == at)
            .map(|m| m.entries.iter().map(|e| e.id).collect::<Vec<_>>());
        assert_eq!(read, expected.map(|id| vec![id]), "{sentence}");
    }
    for &(sentence, expected) in TAKEN_AS {
        let read = analyzer.analyze(sentence).grammar;
        let shows = |id| read.iter().any(|m| m.entries.iter().any(|e| e.id == id));
        assert_eq!(shows(PointId::WoToSuru), expected, "{sentence}");
        // One or the other, never both.
        assert!(!(expected && shows(PointId::ToSuru)), "{sentence}");
    }
    for sentence in [
        "写真展を開催中としている。",
        "彼の批判を偽善であるとして退けた。",
    ] {
        let read = analyzer.analyze(sentence).grammar;
        assert!(
            read.iter()
                .any(|m| m.entries.iter().any(|e| e.id == PointId::ToSuru)),
            "{sentence}"
        );
    }
    for &(sentence, id, expected) in SHOWS {
        let shown = analyzer
            .analyze(sentence)
            .grammar
            .iter()
            .any(|m| m.entries.iter().any(|e| e.id == id));
        assert_eq!(shown, expected, "{sentence}: {id:?}");
    }
}
