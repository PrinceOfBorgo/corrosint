use {
    SearchEngine,
    address_locator::AddressLocatorEngine,
    google_maps::GoogleMapsClient,
    localities::{LocalitiesEngine, LocalitiesInput},
    log::LogEngine,
    osint_core::*,
    pagine_bianche::{PagineBiancheEngine, PagineBiancheInput},
    plot_markers::PlotMarkersEngine,
    std::io::{self, Write},
    uom::si::{f64::Length, length::kilometer},
};

fn clear_screen() {
    print!("\x1B[2J\x1B[1;1H");
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let env = env::Env::from_file(".env")?;
    let google_maps_client = GoogleMapsClient::try_new(env::get(&env, "GOOGLE_API_KEY")?)?;

    loop {
        clear_screen();

        let mut input_name = String::new();
        let mut input_location = String::new();

        print!("Enter the name: ");
        io::stdout().flush()?;
        io::stdin().read_line(&mut input_name)?;
        input_name = input_name.trim_end().to_string();

        print!("Enter the location: ");
        io::stdout().flush()?;
        io::stdin().read_line(&mut input_location)?;
        input_location = input_location.trim_end().to_string();

        let search_results = PagineBiancheEngine
            .search(&PagineBiancheInput::new(input_name, input_location))
            .await?;

        let mut address_locator = AddressLocatorEngine::new(&google_maps_client);
        let locations = address_locator.search(&search_results).await?;

        // let center = google_maps_client
        //     .geocoding()
        //     .with_address("Sansepolcro")
        //     .execute()
        //     .await?
        //     .results
        //     .first()
        //     .cloned()
        //     .unwrap();
        // let locations = LocalitiesEngine::new(&google_maps_client)
        //     .search(&LocalitiesInput::from_max_radius(
        //         center,
        //         Length::new::<kilometer>(50.0),
        //     ))
        //     .await?;

        LogEngine::default().search(&locations).await?;
        PlotMarkersEngine::new().search(&locations).await?;

        println!();

        println!("Enter Q to quit or any other key to perform another search...");
        let mut quit = String::new();
        io::stdout().flush()?;
        io::stdin().read_line(&mut quit)?;
        if quit.trim_end().to_string().to_lowercase() == "q" {
            break;
        }
    }

    Ok(())
}
