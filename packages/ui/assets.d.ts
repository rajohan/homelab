declare module "*.css";

declare module "*.wav" {
    const url: string;
    export default url;
}

declare module "*.svg" {
    const source: string;
    export default source;
}
