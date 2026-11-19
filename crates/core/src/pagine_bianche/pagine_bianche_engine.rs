use {
    super::{pagine_bianche_input::PagineBiancheInput, pagine_bianche_result::PagineBiancheResult},
    crate::SearchEngine,
    scraper::{ElementRef, Html, Selector},
    std::time::Duration,
    urlencoding::encode,
};

const SITE_URL: &str = "https://www.paginebianche.it";
const USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36";
/// Safety net: the site stops at 8 pages of 25 results.
const MAX_PAGES: usize = 20;
/// Pause between page requests, to be gentle with the site.
const PAGE_DELAY: Duration = Duration::from_millis(300);

pub struct PagineBiancheEngine;

impl SearchEngine for PagineBiancheEngine {
    type Input = PagineBiancheInput;
    type Output = Result<Vec<PagineBiancheResult>, reqwest::Error>;

    /// Follows the result pages until `max_results` or the last page.
    async fn search(
        &mut self,
        PagineBiancheInput {
            name,
            location,
            max_results,
        }: &Self::Input,
    ) -> Self::Output {
        let client = reqwest::Client::builder().user_agent(USER_AGENT).build()?;
        let mut url = Some(format!(
            "{SITE_URL}/persone?qs={}&dv={}",
            encode(name),
            encode(location)
        ));
        let mut results = Vec::new();

        for page in 0..MAX_PAGES {
            let Some(page_url) = url.take() else {
                break;
            };
            if results.len() >= *max_results {
                break;
            }
            if page > 0 {
                tokio::time::sleep(PAGE_DELAY).await;
            }

            let html = client
                .get(page_url)
                .send()
                .await?
                .error_for_status()?
                .text()
                .await?;
            let Page { items, next } = parse_html(&html);
            if items.is_empty() {
                break;
            }
            results.extend(items);
            url = next.map(|next| absolute_url(&next));
        }

        results.truncate(*max_results);
        Ok(results)
    }
}

struct Page {
    items: Vec<PagineBiancheResult>,
    /// URL of the next result page, if any.
    next: Option<String>,
}

fn absolute_url(url: &str) -> String {
    if url.starts_with('/') {
        format!("{SITE_URL}{url}")
    } else {
        url.to_owned()
    }
}

fn parse_html(html: &str) -> Page {
    let selector = |s| Selector::parse(s).expect("valid selector");
    let item_selector = selector("div.search-itm");
    let name_selector = selector(".search-itm__rag");
    let address_selector = selector(".search-itm__adr");
    let phone_selector = selector(".search-itm__phone-item");
    let link_selector = selector(".search-itm__info a[href]");
    let next_selector = selector("a.next-page-btn[data-pageurl]");

    let first_text = |item: &ElementRef, selector: &Selector| {
        item.select(selector).next().map(text).unwrap_or_default()
    };

    let document = Html::parse_document(html);
    let items = document
        .select(&item_selector)
        .map(|item| PagineBiancheResult {
            name: first_text(&item, &name_selector),
            address: first_text(&item, &address_selector),
            phones: item
                .select(&phone_selector)
                .map(text)
                .filter(|phone| !phone.is_empty())
                .collect(),
            url: item
                .select(&link_selector)
                .next()
                .and_then(|a| a.value().attr("href"))
                .map(str::to_owned),
        })
        .filter(|item| !item.name.is_empty())
        .collect();
    let next = document
        .select(&next_selector)
        .next()
        .and_then(|a| a.value().attr("data-pageurl"))
        .filter(|url| !url.trim().is_empty())
        .map(str::to_owned);

    Page { items, next }
}
/// Text content with whitespace collapsed.
fn text(element: ElementRef) -> String {
    element
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: &str = r#"
        <div class="search-itm card-listing card-listing--element" data-id="1">
          <div class="search-itm__inner"><div class="search-itm__dx"><div class="search-itm__content">
            <div class="search-itm__info"><div>
              <a class="remove_blank_for_app" href="https://www.paginebianche.it/scheda/roma/mario-rossi.abc">
                <div class="search-itm__header">
                  <h2 class="link-text link-text--large search-itm__rag">
                    ROSSI   MARIO
                  </h2>
                </div>
                <div class="search-itm__adr" data-nosnippet>
                  <svg><path d="M10 13"/></svg>
                  <div >
                    VIA ROMA, 1 - 00100
                    ROMA (RM)
                  </div>
                </div>
              </a>
            </div></div>
          </div></div></div>
          <div class="search-itm__footer"><div class="search-itm__phone"><ul class="list-menu">
            <li class="list-menu-item"><span class="list-menu-item__inner search-itm__phone-item">06 1234567</span></li>
            <li class="list-menu-item"><span class="list-menu-item__inner search-itm__phone-item">333 7654321</span></li>
          </ul></div></div>
        </div>"#;

    #[test]
    fn parses_search_results() {
        let html = format!(
            r#"<html><body>{ITEM}<div class="search-itm"><h2 class="search-itm__rag">BIANCHI ANNA</h2></div></body></html>"#
        );
        let Page { items: results, next } = parse_html(&html);

        assert_eq!(results.len(), 2);
        assert_eq!(next, None, "last page");
        let first = &results[0];
        assert_eq!(first.name(), "ROSSI MARIO");
        assert_eq!(first.address(), "VIA ROMA, 1 - 00100 ROMA (RM)");
        assert_eq!(first.phones(), ["06 1234567", "333 7654321"]);
        assert_eq!(
            first.url(),
            Some("https://www.paginebianche.it/scheda/roma/mario-rossi.abc")
        );

        let second = &results[1];
        assert_eq!(second.name(), "BIANCHI ANNA");
        assert_eq!(second.address(), "");
        assert!(second.phones().is_empty());
        assert_eq!(second.url(), None);
    }

    #[test]
    fn ignores_pages_without_results() {
        let page = parse_html("<html><body><div class='footer'></div></body></html>");
        assert!(page.items.is_empty());
        assert_eq!(page.next, None);
    }

    #[test]
    fn finds_the_next_page() {
        // As served by the site, with HTML entities in the attribute.
        let html = format!(
            r#"<html><body>{ITEM}
            <div class="listing__showmore">
              <a class="chip next-page-btn" data-pageurl="/persone?qs&#x3D;rossi&amp;dv&#x3D;roma&amp;p&#x3D;2" href="">
                <span class="chip__label">Mostra altri risultati</span>
              </a>
            </div></body></html>"#
        );
        let page = parse_html(&html);

        assert_eq!(page.items.len(), 1);
        let next = page.next.as_deref().map(absolute_url);
        assert_eq!(
            next.as_deref(),
            Some("https://www.paginebianche.it/persone?qs=rossi&dv=roma&p=2")
        );
    }
}