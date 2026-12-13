// Mitchell-Netravali reconstruction (B = C = 1/3) for Flutter High sampling.
fn mitchell(distance: f32) -> f32 {
    let x = abs(distance);
    if (x < 1.) {
        return ((7. * x - 12.) * x * x + 16. / 3.) / 6.;
    }
    if (x < 2.) {
        return (((-7. / 3. * x + 12.) * x - 20.) * x + 32. / 3.) / 6.;
    }
    return 0.;
}
