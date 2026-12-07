// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

// Generated from immich-app/ViT-L-16-SigLIP2-384__webli at revision
// 20c4d1191a49d0e0dc4a57e271a6a68fc3e55a1d; every LFS file matches the upstream
// oid at that revision.
const SIGLIP2_FILES: &[RequiredFile] = &[
    RequiredFile {
        path: "config.json",
        sha256: "8e99bf606615d7ef6e008d3e074552484144472199614d69ee1120515e688995",
    },
    RequiredFile {
        path: "textual/model.onnx",
        sha256: "d503868df1eab9a4f0bb7761274757df8caaae8f791c3c28c12d902aa57a64f4",
    },
    RequiredFile {
        path: "textual/onnx__Add_4529",
        sha256: "96298d0e9ef1ff91ccb9ebf5e3b0516dd18e3abbe9b3a9047198dd160647abc8",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4530",
        sha256: "8cd9a711e84b8f35829da2e8308aba1b314788913b46113f87a65e01c5fbb7c9",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4569",
        sha256: "8bcd9fae947e2fcb5fd2640ae1e10d2fd6e910c253740d2ee2173f4ce5d3e8ca",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4570",
        sha256: "25d25fff8971346837055fbd2063a2d74c6186debe6f599573090d2df69d0bb0",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4571",
        sha256: "d722e54a9c3b136ed075172f61de6da4beebbf9de80651b6b1757fd7122f4678",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4610",
        sha256: "73a803e7fbbd18ff471aabc2d84f682c799662dff159a3db7e13d0a8d7a5043e",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4611",
        sha256: "1743a1e7a689f7232d1d8e72387e845fe143f907ab9e867bcc1970befdbc250b",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4612",
        sha256: "575e95b60986547dce34e2a663908dc2852cdde5ea7ead78849e5ff8ce7a5ecf",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4651",
        sha256: "d3328f759a8a1c78188083313f57a96ae09f03842c531df8e24b9734c2bab5fa",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4652",
        sha256: "ebf2a071cb262d814953b09f1ee49976fbf90bd503057cb9a315b99314db6d50",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4653",
        sha256: "549d4236a1c5fcd1b3449670443d5c739966c734522a62896b7f254c75d23c37",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4692",
        sha256: "6eb18939b8285643d2f762eeaab656166f104a915a53699dd8c3a64143782628",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4693",
        sha256: "045527ee754ccf37d05cc3d8e12a4476921efed6bb63c0015079d468288b60f4",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4694",
        sha256: "72d923170816fc964ec8f5e51bdebddae0ca8c7e2a47108c1342621560abd698",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4733",
        sha256: "d938a9ed5d4f32b88e21ad1c101717d3446d586891f20b6456dadc4cf9cf100d",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4734",
        sha256: "74f951be9370b8f5f5967d1b75cb43859f086869bf054dbad66bce976ca8cf84",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4735",
        sha256: "81500e5ba656adb00464f49408ed8a69850b3217fd4ec6146bf116852148bb02",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4774",
        sha256: "f32a68ea9a244d6b355e4a18983c481c913f98254f68f99ce2ee31c1eab90038",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4775",
        sha256: "08c53c63809e9feb18e531f62b99a9f97cbe6a790afbe0925e490078dcd373a3",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4776",
        sha256: "4747795a5c773f4bf1a97ad14531b5cf638fa0f23aa0eaed0827d83131526463",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4815",
        sha256: "9584ecb41051867c9e8014d23cf7e83274ec0cbca0c4e9f7ba7496675ea2cddf",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4816",
        sha256: "5750a0c79c87e40702ac3cd40dd2a360775111a3321369dd347e9baccd209f64",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4817",
        sha256: "444adc2f066a193fa653d62718c7543f2dba6092721f13acd2e46341f3f948cb",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4856",
        sha256: "99c59c51c655853efb2452b6b36c019e5c2f26d507bee2cbe72a7c602ebbc459",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4857",
        sha256: "b4dd782b8f49df9f3e74321d4f7e05ae3b7fb37dc9f26b7f8d730ab54704a5a1",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4858",
        sha256: "9950d2e48003ffda87d48c4894430e837ae0cab25dade96791e3076f266f0d64",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4897",
        sha256: "fe1973d1c3209841717fb775083686856f163f160c4bfe7c2659d23424dc9cb1",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4898",
        sha256: "16879d7006a1811bc7d79fbf6271af96d640e3aba7e81a7aa6258040b811cd90",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4899",
        sha256: "d34a6787038dfcda8f4a207699535de86f33829154a01275ddc11197579cf6b1",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4938",
        sha256: "b65f9ee2ed2e7dc0e7c97ba0c11715a9f862df1417e842744c43d531b4e436c3",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4939",
        sha256: "977f4d597c14b4aa1ac4cbc043d1de7d25064d321995e15af2edf90f562e3965",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4940",
        sha256: "eb25c6010df57cd7f3ce1bd8bf82b6a664a26a8d933e1c48cacf699c932d7fad",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4979",
        sha256: "b217ded6f8bd86d5561d0b4dae1f5125f5acf069b7c1472cda1f4302e03d5560",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4980",
        sha256: "00df65dd6905bebb62c2a096f6b87b719f1fb8ed35fd32ad7eb27e13e8617f7c",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_4981",
        sha256: "a30e76ddd597009746504209ca151f38081c7478be1052cbaa32b3ff3e1710ed",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5020",
        sha256: "c78937bc4adcb58d69082f608bd8deb83428bdb4ea807b701565c6a93171bdc8",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5021",
        sha256: "99d5f86e135339a34f62d8cc02b7c5a085816f3ff028bef858bbaa0b57b8a050",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5022",
        sha256: "5ac059d6d15ca271b27047b51cf00a882230430326693226668abe39d9175d5d",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5061",
        sha256: "19f7fd81fb6d85762558d613f64fbb24164e9d96ac3add7d8cd0da4aa38c7570",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5062",
        sha256: "b934a8229140f7f109c8fa3dfbd6b23a671bd670e6ccaa1413eaf0a5cb64ba43",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5063",
        sha256: "13221f45c03d6bcb57b23e9fb4e9d1c00bc85344c48432cf1095786471005be2",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5102",
        sha256: "405e56a46fc39e989a2481bb453295a8aade7e79dd9b17d6a29638cc634a7b7f",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5103",
        sha256: "7035543bcef40e2a93d03cf31edfbf7fad3c193e8b6621b489d5a5cb6dbb206c",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5104",
        sha256: "a9e29da41ae75e7a8fa63b118b5c69807d1f6adf063c4fe6e82c7f8383e46739",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5143",
        sha256: "07c4bab1d15889032051e9725e2f85bf8e9c4272359127f8e188e6e9b94e630c",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5144",
        sha256: "9baee3d0b2fc4c312900cb43c98fd688eae0cb224abb3941a902a7dae3749241",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5145",
        sha256: "7c1cf2e4be2b9e532f84ecb55441d83073a318a9a99cf56f6ca193a15357ce24",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5184",
        sha256: "8bc0d0a37fbcc1f9ee5d4dc08a0a4cd2d3a815248035afe9fc99857e50aa9d06",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5185",
        sha256: "14d0a3eb46a7518e5148fe182b7436ad80eff0a3b8fad6f441d65813d3436ecb",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5186",
        sha256: "60d54a01a1d039a2011154ad7174cb0995f3ffaeef9b72d8abbea8893ee61b99",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5225",
        sha256: "1a8a826d91dc6d03661948022bc6ca946dc795a96fa452eb67809f5ccd098155",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5226",
        sha256: "c7e5e2d115ad60e0df033238c9b181950c8c7d09bd2c8969de274f66734eff70",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5227",
        sha256: "1efa1f15b5a93c328db426ed0d0cb277002a52db0784895a83c832552dbfc0bc",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5266",
        sha256: "f3ffd2ab883566b7a22fc3ed3d8e93ea3c78586e374e8a902f12beba59cf74bf",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5267",
        sha256: "aed77b178b38095db4f46224f2c51f5a015ea4466eba8f965a989b0a68d6f9c8",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5268",
        sha256: "a2d55689a9f01c3030134c822d5b411402eecc90156023b6197f67878560348f",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5307",
        sha256: "b2ec3e01dbcb33b590470e688c9ac51bae24d400a0fc87a36113b02c5bcc03db",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5308",
        sha256: "8cdf4e4bf57902f847014d876e8d9a6bd714ad764944a338b2720bf0f1c936b5",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5309",
        sha256: "00d230ee943031fd631900533456d113660333d2dffbc94f4a95f1b0b5b9be46",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5348",
        sha256: "fcbcb027f3ae5954e0882371eb3d1739f0e771f642e1de960abfff9becd1d74f",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5349",
        sha256: "2c978808dbb5f20c0309c8f1267353f8c5661a7f2defb533c70c7c7a7f537aae",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5350",
        sha256: "a23939509db7eb2c5ebfbf829da1f7f1def6d4c981d348635eccffc6db376ad2",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5389",
        sha256: "84281bf5d2211f8ef6ee7ca455d894adedcf20ee97c4ae8c227db5ae47c6bf4b",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5390",
        sha256: "0f6b498a63f4cd822356bafe21309fba18da73239fd0f9f2ba150446ad821d51",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5391",
        sha256: "96167490134b7e098b7d7d4157f05ec1a519704c162ed9008de5eff2970388b1",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5430",
        sha256: "dee6496963da6c58e58c08cc9d966fad159d866845e950776adc6c258425feac",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5431",
        sha256: "d68995fcbdbf25cd8d2401833384d0f4b826a26f9eab3fad80fb4fc3f06867b9",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5432",
        sha256: "ef3ce6c92abfcb9a958c9a6e8a29c3ac0c2403a638c7604e8bceb5aa4e7c45d0",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5471",
        sha256: "37dc4622eacb7535f58254d84ceea38ad0b70d8ffa6ba5fa188aaae9648a7c8c",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5472",
        sha256: "f9241c1e86114711c014522ccc7efb8ab9f26fba09d9acddb9f78470c13cb9ae",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5473",
        sha256: "2b315016b0430ecba24d5548f5ddc680970382ce99cab749d48608a8cf19ac65",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5512",
        sha256: "c950d17d58fc5123716bfc86ba997e4f56ca6accb432cf06b7d509975bbdc1d6",
    },
    RequiredFile {
        path: "textual/onnx__MatMul_5513",
        sha256: "d84bbbbee19516772177c92b0ab7a61a76009d434bb84f4d77923545640e2d2a",
    },
    RequiredFile {
        path: "textual/special_tokens_map.json",
        sha256: "db82f8bd9b25d14f9c788e6bde64de84d42f1c2538f1c245ba6cb3e872d14b18",
    },
    RequiredFile {
        path: "textual/text.text_projection.weight",
        sha256: "fe60b206eee196fd7cff7ecafa751a5444bdba61efb7cb7a38e9c72901784b37",
    },
    RequiredFile {
        path: "textual/text.token_embedding.weight",
        sha256: "7cd400f907823fd378812116e508d71e7eaba3d09f57bf93c389d3672b7428a7",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.0.attn.in_proj_bias",
        sha256: "2e1ef245625d1e2dad7b6b24359ab2882665d7f8ee5822905995c0ddec292372",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.0.attn.out_proj.weight",
        sha256: "d0898a9b1efcc99230efb7c676f3ef48eb89364d5fc1722fea7989ce3ca9aba7",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.0.mlp.c_fc.bias",
        sha256: "9a03f84aab5464526bccb76502ae9e6dff235c37175fd597c7eff29b1ad9350a",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.1.attn.in_proj_bias",
        sha256: "bf2048f64a93d6b45d74c0da36e4c7a942f8bb6551860a9b174023234916308b",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.1.attn.out_proj.weight",
        sha256: "a8072ef6c0675857a7828d616ea2eb37d142671935f3e0ddff67fe9ff0fb7add",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.1.mlp.c_fc.bias",
        sha256: "802439d7797ad61c0729edb06143ea425806f0da09681ad708b00293495f8e26",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.10.attn.in_proj_bias",
        sha256: "c43af4dc7e119aa50e450a46a028faf720fd2aabfb3b1bf6aee946c7e1577946",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.10.attn.out_proj.weight",
        sha256: "5b4fe3e4e96748ebefecd36d32aff2f9822cebd90b12cfa6904ec3641eef1ed8",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.10.mlp.c_fc.bias",
        sha256: "d5edbd895808ade6840146a3ba04a2e382cb27f1bc2514e0398f06dec782c4ef",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.11.attn.in_proj_bias",
        sha256: "73f8458d0a12d144eddd83720794d60c2f075e4f0f61d9fd77817e7cd546e198",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.11.attn.out_proj.weight",
        sha256: "ff6def05cf6fdbdc7788bd036106030cb8217add09e46719717021a017979e23",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.11.mlp.c_fc.bias",
        sha256: "b87788ddcf38fa263c6885afa785093912657efc35a5387c06cb82431acfde70",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.12.attn.in_proj_bias",
        sha256: "f3f86dc4ce6c469fc2a65e1ca85277e38e0ba0fd643f3a5b1429231b082816de",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.12.attn.out_proj.weight",
        sha256: "ca259d0303ec78beb0c4d2dde0b2ac0f5c16b9af6ae0afc766f1bf0b0398e49d",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.12.mlp.c_fc.bias",
        sha256: "4c581e90591f708ea761f3b9838a1ba5a9570d51ab200c16591650c90597a3a4",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.13.attn.in_proj_bias",
        sha256: "46fd0fa51f2feb866249abd27830936d0bba7f83fadf086f8c7b54b10998c31d",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.13.attn.out_proj.weight",
        sha256: "1bf9c570477215ca87cee5fe53362e763e09270e757ae7f03c01d38a36bc5edd",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.13.mlp.c_fc.bias",
        sha256: "28a11db9000f603cf53ac75e6036a5fc962f24e902dfdc831b846d00dca094c4",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.14.attn.in_proj_bias",
        sha256: "8885ff7bb1e1428934646290979ba2d0f5b9a29815db449b57844d89520d49a2",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.14.attn.out_proj.weight",
        sha256: "b29f4f65e763e9df0c65602c8bb3109173e7b0561adc2802afd237d3aefecac3",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.14.mlp.c_fc.bias",
        sha256: "be2a7c027d0d50c4fc80165dfc4126eb2826bf9f90f2eda6f36e5d19e3644a31",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.15.attn.in_proj_bias",
        sha256: "e7f30eb93804b5c5cc191f7d85813733c3b88bc63ca579981264c4e56e91cbca",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.15.attn.out_proj.weight",
        sha256: "e95e2132b841c22e1d3bca70a2e5b6a86d88ff912db7af7e96f4dae58d526145",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.15.mlp.c_fc.bias",
        sha256: "ea608e7562847a8688539f81dc876da12625e8f66d63c963e32699f898b5cd42",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.16.attn.in_proj_bias",
        sha256: "9c54f978e51010f17f7b23f975413ac53ec377734ead42c69b493b9ef1a08a2a",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.16.attn.out_proj.weight",
        sha256: "05baefbe33485f01e4e60c8bac5506ba2e5f5b54575a82e64692ba2cd9a5a741",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.16.mlp.c_fc.bias",
        sha256: "9bf00b05b6b989a33843fbb00921e0bdb8abcb27904e3a99469a2e406fc9749b",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.17.attn.in_proj_bias",
        sha256: "33ac3b6c9c50c237be3ca8b5fc33fdbddeeb431ff9683b9780861705eb59465e",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.17.attn.out_proj.weight",
        sha256: "db53347c60134e9729c0eeac35fad1a40552b2c4ad6ee35844f8ab9e7c748812",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.17.mlp.c_fc.bias",
        sha256: "bf59eef54807ee0b1bcba2bb6ff7e99555f2e414f6321ca2440689b28036b4da",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.18.attn.in_proj_bias",
        sha256: "1c91f9935fe073c122f32ab6bab8e06d3878b7f11c2f188376060b27e122dc6e",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.18.attn.out_proj.weight",
        sha256: "2c197874316f5160b06e8754e0d566150d977e099f573d54dc56a5fe185d51ea",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.18.mlp.c_fc.bias",
        sha256: "abc17718b0906d49c88893f4cff073538eade3cfb3f1297d8482ef4023c8b482",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.19.attn.in_proj_bias",
        sha256: "312f92f144b31e92af4d170c567ed47ff9cdbde5fb91632065bab6476beda8d6",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.19.attn.out_proj.weight",
        sha256: "1522ecadfdf1f56d787ee2b4c7237799272e4176332222729c74d685df5ad2fd",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.19.mlp.c_fc.bias",
        sha256: "01b648955db1070fa864ac9f0e1a37888bbf62ce08e42719ac8ab65303cc9a49",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.2.attn.in_proj_bias",
        sha256: "1595ecded731b2afe33ada275181874b162fae863728c6d5b42e6635f901a50d",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.2.attn.out_proj.weight",
        sha256: "af0af784b94d6ce7aec260deb82dbc0a4e1bd87c31588513a6d0df154eecd0fe",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.2.mlp.c_fc.bias",
        sha256: "d1d487eee2604939a7bd9ab2b0811ec72983a4e4b09eeac66bd8ddbb633f3caa",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.20.attn.in_proj_bias",
        sha256: "f9576605966fe9023f088ee4dbd13038404bfe596a75c74536870507b381857d",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.20.attn.out_proj.weight",
        sha256: "4fe410fa27dc245af87b647b61d893ee0ab16c453b51efa5077e98dc7307aa5d",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.20.mlp.c_fc.bias",
        sha256: "becc920ca437926347a44c2d5807a1ce8cd794c6b6b98dc1a54aa670c87fb482",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.21.attn.in_proj_bias",
        sha256: "76d2c1cfa12f71add87f7c38632ab44471c1bd3e40d1625db3e20c2025559f56",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.21.attn.out_proj.weight",
        sha256: "aa86dbfd56ab34b66f6056e29dad0726d5d8a20f129606b9ae227bb14961b006",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.21.mlp.c_fc.bias",
        sha256: "61946c462fd63b0935d3b7deb3002a0fe71449602beefb0c28132651fb51b351",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.22.attn.in_proj_bias",
        sha256: "f419b10d8dae5e56cec2f831bfe64238ff4d14cd3b79f46523dcb3cab31c9772",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.22.attn.out_proj.weight",
        sha256: "41662faafa85ed094cf3404338f5d61b8119609360cd9325bd1c812527533539",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.22.mlp.c_fc.bias",
        sha256: "3e125ff3d3d5d50fa45b92c1cdb64bfd9f787f3193449f2e55dcaa07d1e57a6a",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.23.attn.in_proj_bias",
        sha256: "47d385bba9ca5a2454acb9546d9aa80e18ec463fd15e7bb9890bf5360b056939",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.23.attn.out_proj.weight",
        sha256: "7b35343bdc98c3fd6ef97c51477096a2135d738f5d29480b10f68575ee072d3a",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.23.mlp.c_fc.bias",
        sha256: "815ca441251328667a24e1401ed518f5d204577f975243927eb7e1d3268c4053",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.3.attn.in_proj_bias",
        sha256: "1b52a9a5d457e32be2b1ad4d2f2a44575186469b6c02ed4fa5df91887dd52460",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.3.attn.out_proj.weight",
        sha256: "fe3f952e3b0ec0f7511bb6ac05dca6a010393fe9f5f00ca6a0806c4e40082f7a",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.3.mlp.c_fc.bias",
        sha256: "91d3d2500e7e016cd0cf96656e96982a909e32f8d6fd14025c0a1e6a564b321c",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.4.attn.in_proj_bias",
        sha256: "4ebb6e663626f06310f259dfaaaa3d05a684f3d301688cf0e1132acc562dca20",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.4.attn.out_proj.weight",
        sha256: "c28c8f924a0c843faad35b77686cd0d99b276c73f00d75b3a9ebcc5280f6f4ae",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.4.mlp.c_fc.bias",
        sha256: "2a68272cdad2c22c49abb716f47e459df439295f175dbf1582955cdbb20584e4",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.5.attn.in_proj_bias",
        sha256: "1848a68de79139bebdd25f7fe75395da101d6cdfe25273f2de29955fc8e0a091",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.5.attn.out_proj.weight",
        sha256: "31b0ad026075876fed075c551e53f07fc91c4236648a568e1e8382762b574722",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.5.mlp.c_fc.bias",
        sha256: "a883478ec7770358baf3679066e3d13a93825edd5c40671adacfb619d7276e07",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.6.attn.in_proj_bias",
        sha256: "da7bd1d9dbfe9ff23cfbc44d01b461c273c0658a081cb85c9f766d0c408304c2",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.6.attn.out_proj.weight",
        sha256: "015096702a3610ce2e23e65921dbb0e0bf710470fd7d638f3229335483ec7f92",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.6.mlp.c_fc.bias",
        sha256: "3e4d3ca457f7deca33e2e1825176ffa1e3418a216a1973181c09a3c431f10067",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.7.attn.in_proj_bias",
        sha256: "8148ef25882a1f42a5c2b85d41399b98da9880a5db879c5da196e55a4417a221",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.7.attn.out_proj.weight",
        sha256: "6a93b759928614898ad21516dd5021ac89c8272c58e7fa899ce6b561016130c5",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.7.mlp.c_fc.bias",
        sha256: "732d49a4c4ea4857d60913c9d9414f275fb166136866ab26d452cf80a1daf176",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.8.attn.in_proj_bias",
        sha256: "d7f89fe8e2bf03d729ce990f639655a3051f0614f574eb0c160ef27e043f334a",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.8.attn.out_proj.weight",
        sha256: "160a4843d77ed2a8405e668e817d3da8d729c65fadb80e296e69e8b01afec074",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.8.mlp.c_fc.bias",
        sha256: "06ba44a367fc0495784e703aa934b55084b2b5ae303f303675c59aebb0c177d4",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.9.attn.in_proj_bias",
        sha256: "1814e3ba2eeb2f64c1d0ed705f6d8e752e2e34724047f66bb4416d64b0037869",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.9.attn.out_proj.weight",
        sha256: "02d14c7ce9e891e565af65823a3491e29d9f407d819e64012555cbcc612b4e81",
    },
    RequiredFile {
        path: "textual/text.transformer.resblocks.9.mlp.c_fc.bias",
        sha256: "2fa1886f401abad5aefac097a25db20a1933022ddb3cb0510883536239c0f5e6",
    },
    RequiredFile {
        path: "textual/tokenizer.json",
        sha256: "220c63d496e0c14e63eb656c91e0215e926202e4c74b1f089e09f1920d779b04",
    },
    RequiredFile {
        path: "textual/tokenizer_config.json",
        sha256: "958146aa289a0a39e4fcb20087a78facb157d29c7ef017374ac3ccab0549aae4",
    },
    RequiredFile {
        path: "visual/model.onnx",
        sha256: "6d0bdc5166de8e1570c4a8b5f8b74c78ee5b636f3e0ce869e8cc6d236fd291fa",
    },
    RequiredFile {
        path: "visual/preprocess_cfg.json",
        sha256: "0360b111c638e1f8ec609ac94cbf91a4f7814db5ed7ded2a66a5b32f05d97bd2",
    },
];
