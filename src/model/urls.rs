use url::Url;

pub(crate) fn checked_artwork(raw: &str) -> Option<Url> {
    checked_url_for(
        raw,
        &[
            "vkuserphoto.ru",
            "vkuserphoto.com",
            "ytimg.com",
            "ggpht.com",
            "googleusercontent.com",
            "sndcdn.com",
        ],
    )
}

pub(crate) fn checked_url(raw: &str) -> Option<Url> {
    checked_url_for(raw, &[])
}

fn checked_url_for(raw: &str, additional_domains: &[&str]) -> Option<Url> {
    let url = Url::parse(raw).ok()?;
    let host = url.host_str()?;
    let trusted = [
        "vk.com",
        "vk.ru",
        "vkuseraudio.ru",
        "vkuseraudio.com",
        "vkuseraudio.net",
        "userapi.com",
        "vk-cdn.net",
        "vkuser.net",
        "okcdn.ru",
    ];
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && trusted
            .into_iter()
            .chain(additional_domains.iter().copied())
            .any(|base| {
                host == base
                    || host
                        .strip_suffix(base)
                        .is_some_and(|left| left.ends_with('.'))
            }))
    .then_some(url)
}
