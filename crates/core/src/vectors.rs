// Made with Python's hashlib and OpenSSL, not with this crate.
const VDO_PASSWORD: &str = "8d90d86b9f0eca584aba3406f46adb30";
const KEY: &str = "grtJOXNq8WsUinVC7XSu7y28zRD_fffmnkanZfFbors";
const TEXT: &str = "size 1920 1080, żółw, longer than one block";
const SEALED_1: &str = "1 F923QUX0V9M3YLsXseqBIK3bjynN15BoO9NzjXT1Xa7TXetQjEb4UeSRNrf7Fw PPueiMqe8-pPISNlzDzpMA";
const SEALED_2: &str = "2 3VtEtl_QFBNq9cFV1SstEf6NHYJbqDk6Qf-jh7VgNgC_8Porc5BbkSHtqulYsg GtJho_E4WHnG76rdGcA4wg";

// A whole introduction the way version 2.3 does it.
const FRIEND_NONCE: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";
const HELLO_2_3: &str = "h2 AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE Wm_Dqw - 2.3.0 iiCY19fcieWokFJ0ldO8iuKsaYR1Hmgl22hWnfd5CaM";
const REPLY_2_3: &str = "h2 AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI wlPGiIlH1LDj0KQRrkT-3FYrYgD1A9IFdeQhpqkZqI4";
const HOST_SAYS_IN: &str = "b 1 M6k R_oqtANu0Dop5J0Ky7NaBg";
const HOST_FAST: &str = "1 ZTOdKbfMHe9FE18 _k9yP54Fvf_XCy_X3qUPjw";
const FRIEND_READY: &str = "b 1 r7SXKhA yTEIcAeuPiXH5ixv-HgFOg";
const FRIEND_FAST: &str = "1 V6KZlSY 659o6e3luGl0wAhRdqFNqg";
const RESUME_KEY: &str = "78GGCK-2fGDnp8l9_hhYgkdXvRUV1uqr1LtK1Fepedc";
const QUIT: &str = "q sYibFGEGbHwI8eTPKx7WLqIbkSxrt9moobGXZf1VTOk";
const OLD_PAGE: &str = "h AwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwM Wm_Dqw - _O0kD7W1KnQloyNscH8nlrhnOW_3V6euukX1XJoJ6y0";
