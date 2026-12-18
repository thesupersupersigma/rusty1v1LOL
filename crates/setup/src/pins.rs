// Written by tools/setup_pins.py (run it again to change a version): every download of the setup, per
// platform. Do not edit by hand.

/// What a download is, which says where it goes and how it is unpacked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Python,
    Dotnet,
    AssetRipper,
    /// A wheel or source package for pip.
    Package,
}

pub struct Pin {
    pub kind: Kind,
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

pub const PYTHON: &str = "3.12.16";
pub const DOTNET: &str = "10.0.16";
pub const ASSETRIPPER: &str = "2.0.0";

pub const PINS: &[(&str, &[Pin])] = &[
    ("linux-x64", &[
        Pin {
            kind: Kind::Python,
            url: "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.12.16%2B20261215-x86_64-unknown-linux-gnu-install_only_stripped.tar.gz",
            bytes: 31010528,
            sha256: "482ab7e324d42b0701f9ae88a8a86e9591b84a9a89d69e91d760796474609aad",
        },
        Pin {
            kind: Kind::Dotnet,
            url: "https://builds.dotnet.microsoft.com/dotnet/Runtime/10.0.16/dotnet-runtime-10.0.16-linux-x64.tar.gz",
            bytes: 36689690,
            sha256: "44eba45968ab7c657bb4eed34de8833c0e682703ab86d0748bb837f0e349f123",
        },
        Pin {
            kind: Kind::AssetRipper,
            url: "https://github.com/AssetRipper/AssetRipper/releases/download/2.0.0/AssetRipper_linux_x64.tar.xz",
            bytes: 30834604,
            sha256: "6f5d4352d36795b944243eb3ec790ec37dbca6d6756e52605bc8616e042d384e",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/00/db/39d6b4c9081314def979241e598e76b9c7954f5f06b2266ebe2e5f60f780/unitypy-1.25.4-cp312-cp312-manylinux_2_24_x86_64.manylinux_2_28_x86_64.whl",
            bytes: 1330041,
            sha256: "b219cceb76fcb4508f04d02a0b374c56c0c8f18ee1a201143b33b18da5e03a68",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/55/d9/e3867222474f6c1b76e89f3bd914595af69f55bf2c1866e984c548afdc15/lz4-4.4.5-cp312-cp312-manylinux2014_x86_64.manylinux_2_17_x86_64.manylinux_2_28_x86_64.whl",
            bytes: 1368249,
            sha256: "24092635f47538b392c4eaeff14c7270d2c8e806bf4be2a6446a378591c5e69e",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/b6/cc/b0b5b6b1ff4544bec3a702d5ad2e0badf22db296d16277a6ee59dabaffdc/brotli-1.2.1-cp312-cp312-manylinux2014_x86_64.manylinux_2_17_x86_64.whl",
            bytes: 1420478,
            sha256: "4b9dd0173ca5e01d1eb307d3c184fe8c09bdc168ede560889b1018d216d38c61",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/84/21/a35af28dcc61f37ed850a2d64c65c701321dfbf25085e469d5559360cbbf/pillow-12.3.0-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl",
            bytes: 6940830,
            sha256: "78cb2c6865a35ab8ff8b75fd122f6033b92a62c82801110e48ddd6c936a45d91",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/8b/89/4bb28293d4b49834386a81e9f89008dc872da5ee0564e370f560e16869a2/texture2ddecoder-1.0.6-cp311-abi3-manylinux2014_x86_64.manylinux_2_17_x86_64.manylinux_2_28_x86_64.whl",
            bytes: 399552,
            sha256: "09b98ea4d66e21aca42558727dc609a8a952e2b6eb09d0ee8e0e52ba14b7848a",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/d1/b1/07d7955b6c25aa5c56c427125a32ea8431e61edf4df79a54e14329b3a7f7/etcpak-0.9.15-cp37-abi3-manylinux_2_17_x86_64.manylinux2014_x86_64.whl",
            bytes: 2610903,
            sha256: "b75248c4869c7fddf1e5bba4be02a504da08cffb17434dcdb5bc618869d4ea0a",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/08/a3/4a0399ef6f14cf3738eafb14cc89d890bdc8eae2b5c5eaaf6ab74495c9af/astc_encoder_py-0.1.12-cp37-abi3-manylinux_2_17_x86_64.manylinux2014_x86_64.whl",
            bytes: 4764225,
            sha256: "1a3c0efc3187e06fd1d5992a986220a5921498c35c44d1edbd9b2971c71a8a4f",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/06/05/ee5faa11bfc7828e498cbe60df5af3eb383a22ad49643164544370271808/archspec-0.2.9-py3-none-any.whl",
            bytes: 89526,
            sha256: "67351c3a1284f965d3c610ba0c1f793718c207ecb9b071779090372eb2884c6c",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/ab/db/b11623615ddbdda3f5c68acd04da2b25ae32fc7668c488538c4092f4f1a2/fmod_toolkit-0.1.3-cp38-abi3-manylinux_2_5_x86_64.manylinux1_x86_64.manylinux_2_17_x86_64.manylinux2014_x86_64.whl",
            bytes: 700410,
            sha256: "7ea99e5b8792e28c6a678ba55d929737c0a93faea0b66998f2bbadd09e06065d",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/2c/7b/f7fdcdf6a6e8fd951c41e91baae8c1cecfffc2ed3199157afd6ab5728716/pyfmodex-0.7.2-py3-none-any.whl",
            bytes: 126703,
            sha256: "1c42112b788e80ee7b4b57ae25bbbc0a98eb1e32a8e7c9e1246698cdf72efa9d",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/6c/c0/a98505f18594f1bce828bb159cec0fcf9860562f1a2c85913409fc8f3d9e/fsspec-2026.9.0-py3-none-any.whl",
            bytes: 221738,
            sha256: "8dd6e646e99ea382bd85f97a45e6b526a442d79423a7dc673f1e2756d05fcb5f",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/64/b4/17d4b0b2a2dc85a6df63d1157e028ed19f90d4cd97c36717afef2bc2f395/attrs-26.1.0-py3-none-any.whl",
            bytes: 67548,
            sha256: "c647aa4a12dfbad9333ca4e71fe62ddc36f4e63b2d260a37a8b83d2f043ac309",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/ef/55/6dc6d6bb953bdfc52519a0059592c52b6e3b8ad51cf8256dffceb55b0610/setuptools-84.2.1-py3-none-any.whl",
            bytes: 876263,
            sha256: "ca140b45d5325a9478f880e351484f62fef15f336462e449ca0c03c873d589c2",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/fa/02/654a73cbd323970b5c1551881968dbadec1d697984fff5fdd33b66764dfc/tpk_ar-0.2.4.tar.gz",
            bytes: 10796,
            sha256: "d64897e5a0bcddd58e8a7d4dd922f372da984a0f98bc3b460ec869aab906ee78",
        },
    ]),
    ("macos-x64", &[
        Pin {
            kind: Kind::Python,
            url: "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.12.16%2B20261215-x86_64-apple-darwin-install_only_stripped.tar.gz",
            bytes: 22298272,
            sha256: "c6383b7e07bfda82bde259e716b1a66b57e794601bc883c4a60a14d5685fa995",
        },
        Pin {
            kind: Kind::Dotnet,
            url: "https://builds.dotnet.microsoft.com/dotnet/Runtime/10.0.16/dotnet-runtime-10.0.16-osx-x64.tar.gz",
            bytes: 35621411,
            sha256: "d8ff8ec4cf6d5b55f30a144e24b6127a0fcf14ba1a0f88eeee29a6c1fe1288d2",
        },
        Pin {
            kind: Kind::AssetRipper,
            url: "https://github.com/AssetRipper/AssetRipper/releases/download/2.0.0/AssetRipper_mac_x64.tar.xz",
            bytes: 31545636,
            sha256: "1b3836f135d16845cb57595fadff5739cbb86d28caaf621005b4301dba9b5a56",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/a7/09/437d89c27e656603075d81429814d57e462dfbf7e13c88b215956b8cf5ae/unitypy-1.25.4-cp312-cp312-macosx_10_13_x86_64.whl",
            bytes: 446507,
            sha256: "9d221ef1a29b32e13bcc41be24585157a835245db4f3a9fc84db43ca12a7875c",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/1b/ac/016e4f6de37d806f7cc8f13add0a46c9a7cfc41a5ddc2bc831d7954cf1ce/lz4-4.4.5-cp312-cp312-macosx_10_13_x86_64.whl",
            bytes: 207163,
            sha256: "df5aa4cead2044bab83e0ebae56e0944cc7fcc1505c7787e9e1057d6d549897e",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/98/c3/59d6445882214a47eab34e763aacc8dce18c4e7f9c5e2d9c95df9a7f7a3d/brotli-1.2.1-cp312-cp312-macosx_10_13_x86_64.whl",
            bytes: 442271,
            sha256: "de499e2492c8106a5e163d3cf5b6726e2797f9234cfbc6055fbb5f9d8f198f39",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/37/bf/fb3ebff8ddcb76aac5a01389251bbbb9519922a9b520d8247c1ca864a25d/pillow-12.3.0-cp312-cp312-macosx_10_13_x86_64.whl",
            bytes: 5345969,
            sha256: "ba09209fbe443b4acccebe845d8a138b89a8f4fbaeedd44953490b5315d5e965",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/3a/b2/b01747f95b21e314b96d54a00d99f7ab0b3987928dbfdf312fc01b527be4/texture2ddecoder-1.0.6-cp311-abi3-macosx_10_9_x86_64.whl",
            bytes: 94222,
            sha256: "bc09a8f3b5717c8a4a41be57a0a39dee3378aebfcc3ed0a25331728496886548",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/84/cb/d302b8aaa77ec2b8b468731237d72d6832c96a18b944c0a34f21eacd4d79/etcpak-0.9.15-cp37-abi3-macosx_10_9_x86_64.whl",
            bytes: 368722,
            sha256: "ead1fa47527b9d216be50f65ab4cc728ced93dafea773139026ad6268934fb6f",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/c6/ee/36a2660bb7dc6dcfe1f1c8458c207b08f86917250398dde214fe7e404591/astc_encoder_py-0.1.12-cp37-abi3-macosx_10_9_x86_64.whl",
            bytes: 551079,
            sha256: "0274f444fd7630f86eee4b76030322ac38508ab81b102e93e3699d17a88f5d4e",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/06/05/ee5faa11bfc7828e498cbe60df5af3eb383a22ad49643164544370271808/archspec-0.2.9-py3-none-any.whl",
            bytes: 89526,
            sha256: "67351c3a1284f965d3c610ba0c1f793718c207ecb9b071779090372eb2884c6c",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/8d/5a/e974f1196f47d6a0864b9ac0b1610867090c1b6f0a8211a41ddf14ec3c20/fmod_toolkit-0.1.3-cp38-abi3-macosx_10_9_x86_64.whl",
            bytes: 1151250,
            sha256: "c6c5a1c3db73e5d12d34760805e87aa85f493101e5ff4ef1a595407258c94dc3",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/2c/7b/f7fdcdf6a6e8fd951c41e91baae8c1cecfffc2ed3199157afd6ab5728716/pyfmodex-0.7.2-py3-none-any.whl",
            bytes: 126703,
            sha256: "1c42112b788e80ee7b4b57ae25bbbc0a98eb1e32a8e7c9e1246698cdf72efa9d",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/6c/c0/a98505f18594f1bce828bb159cec0fcf9860562f1a2c85913409fc8f3d9e/fsspec-2026.9.0-py3-none-any.whl",
            bytes: 221738,
            sha256: "8dd6e646e99ea382bd85f97a45e6b526a442d79423a7dc673f1e2756d05fcb5f",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/64/b4/17d4b0b2a2dc85a6df63d1157e028ed19f90d4cd97c36717afef2bc2f395/attrs-26.1.0-py3-none-any.whl",
            bytes: 67548,
            sha256: "c647aa4a12dfbad9333ca4e71fe62ddc36f4e63b2d260a37a8b83d2f043ac309",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/ef/55/6dc6d6bb953bdfc52519a0059592c52b6e3b8ad51cf8256dffceb55b0610/setuptools-84.2.1-py3-none-any.whl",
            bytes: 876263,
            sha256: "ca140b45d5325a9478f880e351484f62fef15f336462e449ca0c03c873d589c2",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/fa/02/654a73cbd323970b5c1551881968dbadec1d697984fff5fdd33b66764dfc/tpk_ar-0.2.4.tar.gz",
            bytes: 10796,
            sha256: "d64897e5a0bcddd58e8a7d4dd922f372da984a0f98bc3b460ec869aab906ee78",
        },
    ]),
    ("macos-arm64", &[
        Pin {
            kind: Kind::Python,
            url: "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.12.16%2B20261215-aarch64-apple-darwin-install_only_stripped.tar.gz",
            bytes: 22754654,
            sha256: "608715a9847420a9928bdf8d2fb8138b85fdd688880a5f957c25513160597255",
        },
        Pin {
            kind: Kind::Dotnet,
            url: "https://builds.dotnet.microsoft.com/dotnet/Runtime/10.0.16/dotnet-runtime-10.0.16-osx-arm64.tar.gz",
            bytes: 33268190,
            sha256: "fa832935df78a4fc7888645bc7adf7fa6ec402acb94b3b032e32d74904409b52",
        },
        Pin {
            kind: Kind::AssetRipper,
            url: "https://github.com/AssetRipper/AssetRipper/releases/download/2.0.0/AssetRipper_mac_arm64.tar.xz",
            bytes: 27205056,
            sha256: "237a6da404bf089c5e5c71a5a9a698c2ea580872292dfa5ce21e25fd1dbe9045",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/01/cc/aaf0345808d4921ca8faa600949a0f6707e6be8a0b83cc0af3c09edfc2f5/unitypy-1.25.4-cp312-cp312-macosx_11_0_arm64.whl",
            bytes: 442818,
            sha256: "e750e26b942d0c03312e9f8c195f8a18ceb4016792ada1bace5f0340799c5542",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/8d/df/0fadac6e5bd31b6f34a1a8dbd4db6a7606e70715387c27368586455b7fc9/lz4-4.4.5-cp312-cp312-macosx_11_0_arm64.whl",
            bytes: 207150,
            sha256: "6d0bf51e7745484d2092b3a51ae6eb58c3bd3ce0300cf2b2c14f76c536d5697a",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/34/5d/dcf82117cbb506cfe0b75a00c34f2f7e850e5d933d80c0e50e2a191f1fee/brotli-1.2.1-cp312-cp312-macosx_10_13_universal2.whl",
            bytes: 861663,
            sha256: "3975fb11f63e212b87a087e4a910187b522c6969a4989ca362d6f85f9dc36acd",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/d8/66/9a386a92561f402389a4fc70c18838bf6d35eb5eb5c6850b4b2dc64f5048/pillow-12.3.0-cp312-cp312-macosx_11_0_arm64.whl",
            bytes: 4780323,
            sha256: "ffd0c5368496f41b0944be820fcb7a838aa6e623d250b01acf2643939c3f99d7",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/af/39/e95286fdff39227eef8741c3138dfec22bbbaf4bea966ae081df1e664ba5/texture2ddecoder-1.0.6-cp311-abi3-macosx_11_0_arm64.whl",
            bytes: 89260,
            sha256: "ebb12555f8774a2e497c92803102224546abe4d9bb8d10c77c2f300f07ce6ed9",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/17/6c/501e3c4307ce022d2522af84e78dd03c4e225870f7484ccb5d4302b7c0ec/etcpak-0.9.15-cp37-abi3-macosx_11_0_arm64.whl",
            bytes: 185525,
            sha256: "b96260c18ff79387d9b003c9188196c2490bdcd3420496fcf544f246a534c31b",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/96/6c/096111aa3b31149edf384f24272086ca91d224f0fb2dcdeb2c21cf47ffd7/astc_encoder_py-0.1.12-cp37-abi3-macosx_11_0_arm64.whl",
            bytes: 272780,
            sha256: "b7fdd11d997610da9e64a91bb031a5e18f41cfd20315763019fb14227b461c85",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/06/05/ee5faa11bfc7828e498cbe60df5af3eb383a22ad49643164544370271808/archspec-0.2.9-py3-none-any.whl",
            bytes: 89526,
            sha256: "67351c3a1284f965d3c610ba0c1f793718c207ecb9b071779090372eb2884c6c",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/3a/15/ea58b59d424f6a5751c555acc9b31d65afff5d6db2b80979877751c58657/fmod_toolkit-0.1.3-cp38-abi3-macosx_11_0_arm64.whl",
            bytes: 1151247,
            sha256: "c54c6503ee7b99522a7bee9463b706bc8ed68c3cbdf2b214203a13668526802b",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/2c/7b/f7fdcdf6a6e8fd951c41e91baae8c1cecfffc2ed3199157afd6ab5728716/pyfmodex-0.7.2-py3-none-any.whl",
            bytes: 126703,
            sha256: "1c42112b788e80ee7b4b57ae25bbbc0a98eb1e32a8e7c9e1246698cdf72efa9d",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/6c/c0/a98505f18594f1bce828bb159cec0fcf9860562f1a2c85913409fc8f3d9e/fsspec-2026.9.0-py3-none-any.whl",
            bytes: 221738,
            sha256: "8dd6e646e99ea382bd85f97a45e6b526a442d79423a7dc673f1e2756d05fcb5f",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/64/b4/17d4b0b2a2dc85a6df63d1157e028ed19f90d4cd97c36717afef2bc2f395/attrs-26.1.0-py3-none-any.whl",
            bytes: 67548,
            sha256: "c647aa4a12dfbad9333ca4e71fe62ddc36f4e63b2d260a37a8b83d2f043ac309",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/ef/55/6dc6d6bb953bdfc52519a0059592c52b6e3b8ad51cf8256dffceb55b0610/setuptools-84.2.1-py3-none-any.whl",
            bytes: 876263,
            sha256: "ca140b45d5325a9478f880e351484f62fef15f336462e449ca0c03c873d589c2",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/fa/02/654a73cbd323970b5c1551881968dbadec1d697984fff5fdd33b66764dfc/tpk_ar-0.2.4.tar.gz",
            bytes: 10796,
            sha256: "d64897e5a0bcddd58e8a7d4dd922f372da984a0f98bc3b460ec869aab906ee78",
        },
    ]),
    ("windows-x64", &[
        Pin {
            kind: Kind::Python,
            url: "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.12.16%2B20261215-x86_64-pc-windows-msvc-install_only_stripped.tar.gz",
            bytes: 22404750,
            sha256: "51ce1061f62891598a63d3adefd55d4e6381ac82f2d2dbc7fe352511789831da",
        },
        Pin {
            kind: Kind::Dotnet,
            url: "https://builds.dotnet.microsoft.com/dotnet/Runtime/10.0.16/dotnet-runtime-10.0.16-win-x64.zip",
            bytes: 36983775,
            sha256: "d1259eddbd6dcbceee3ec848373bbd22dffc49961807fea1912e2da29ce61e74",
        },
        Pin {
            kind: Kind::AssetRipper,
            url: "https://github.com/AssetRipper/AssetRipper/releases/download/2.0.0/AssetRipper_win_x64.zip",
            bytes: 44439367,
            sha256: "9a7ef0e7c5c3ea5b90b4e6d855e2d98d5f7ec8c3f9e26fccbc194c6a7b01baf7",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/5a/ff/916b14f08ebbf4ee30a29e4b5bec592ed62dc0c0b9276a95f903a1da102c/unitypy-1.25.4-cp312-cp312-win_amd64.whl",
            bytes: 438396,
            sha256: "5e3f6fa44e23e7fc52a32f128d709a97901e0d10e3d87e0b602c5f5a58e3a4ef",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/a5/0b/a54cd7406995ab097fceb907c7eb13a6ddd49e0b231e448f1a81a50af65c/lz4-4.4.5-cp312-cp312-win_amd64.whl",
            bytes: 99497,
            sha256: "713a777de88a73425cf08eb11f742cd2c98628e79a8673d6a52e3c5f0c116f33",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/3e/82/b7f6c56393f2224ff4108cf1cc255921be1c0ae5962163edbe367c8a55bc/brotli-1.2.1-cp312-cp312-win_amd64.whl",
            bytes: 371081,
            sha256: "f5342b8256476554b4045db8b7bf4dc4044d0405485f220f0cd80764bc0d7faf",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/45/89/da2f7971a317f83d807fdd4065c0af40208e59e692cc43d315a71a0e96d1/pillow-12.3.0-cp312-cp312-win_amd64.whl",
            bytes: 7227137,
            sha256: "a2b55dd6b2a4c4b7d87ffa56bdb33fdc5fdb9a462173861a7bc097f17d91cb09",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/ac/f8/cbbefcb1b3435aea8ef1b3d65622c933f79ea7c70af4d4571f667277cc86/texture2ddecoder-1.0.6-cp311-abi3-win_amd64.whl",
            bytes: 64500,
            sha256: "1bad8209d9dfbfc7daf13ea2e545236ea2bbc1e423b2992b6e7563909975a47b",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/65/d5/6659ba74d4fec78a46dcf4ae6780c6fac34acf041c8e4d63bba709995a4d/etcpak-0.9.15-cp37-abi3-win_amd64.whl",
            bytes: 1132728,
            sha256: "669d902eeb774bc6d4df226183c09c3d03c9fc0f47b4c0c20030fc2b39eec2f2",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/81/36/9c36fdcedc314f514298f602661518a1525bcb37d81c1197fc290bce8484/astc_encoder_py-0.1.12-cp37-abi3-win_amd64.whl",
            bytes: 2533265,
            sha256: "a45d375fc6b0ff2cd3d772aab3eef19a6b7f3e067306e11fab37820ea9576121",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/06/05/ee5faa11bfc7828e498cbe60df5af3eb383a22ad49643164544370271808/archspec-0.2.9-py3-none-any.whl",
            bytes: 89526,
            sha256: "67351c3a1284f965d3c610ba0c1f793718c207ecb9b071779090372eb2884c6c",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/4e/6b/608e1f9467fa54e370b9643d25d9be21e10cc1370cd4261f828a2c5e932a/fmod_toolkit-0.1.3-cp38-abi3-win_amd64.whl",
            bytes: 795705,
            sha256: "33256c13ab84deadc443c6fd428938827469b0df964261c314863b430239dee2",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/2c/7b/f7fdcdf6a6e8fd951c41e91baae8c1cecfffc2ed3199157afd6ab5728716/pyfmodex-0.7.2-py3-none-any.whl",
            bytes: 126703,
            sha256: "1c42112b788e80ee7b4b57ae25bbbc0a98eb1e32a8e7c9e1246698cdf72efa9d",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/6c/c0/a98505f18594f1bce828bb159cec0fcf9860562f1a2c85913409fc8f3d9e/fsspec-2026.9.0-py3-none-any.whl",
            bytes: 221738,
            sha256: "8dd6e646e99ea382bd85f97a45e6b526a442d79423a7dc673f1e2756d05fcb5f",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/64/b4/17d4b0b2a2dc85a6df63d1157e028ed19f90d4cd97c36717afef2bc2f395/attrs-26.1.0-py3-none-any.whl",
            bytes: 67548,
            sha256: "c647aa4a12dfbad9333ca4e71fe62ddc36f4e63b2d260a37a8b83d2f043ac309",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/ef/55/6dc6d6bb953bdfc52519a0059592c52b6e3b8ad51cf8256dffceb55b0610/setuptools-84.2.1-py3-none-any.whl",
            bytes: 876263,
            sha256: "ca140b45d5325a9478f880e351484f62fef15f336462e449ca0c03c873d589c2",
        },
        Pin {
            kind: Kind::Package,
            url: "https://files.pythonhosted.org/packages/fa/02/654a73cbd323970b5c1551881968dbadec1d697984fff5fdd33b66764dfc/tpk_ar-0.2.4.tar.gz",
            bytes: 10796,
            sha256: "d64897e5a0bcddd58e8a7d4dd922f372da984a0f98bc3b460ec869aab906ee78",
        },
    ]),
];
