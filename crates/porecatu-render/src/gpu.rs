// SPDX-License-Identifier: GPL-3.0-or-later

//! `GpuContext`: os recursos `wgpu`/`glyphon` que não variam por janela --
//! `Instance`, `Adapter`, `Device`, `Queue`, atlas de glyphs, pipeline de
//! quads, o `TextMeasurer` do processo (ADR-0018). Um por processo; cada
//! janela ganha sua [`crate::WindowSurface`], que reusa tudo isto.

use std::sync::Arc;

use wgpu::rwh::{HasDisplayHandle, HasWindowHandle};

use crate::blit::BlitShared;
use crate::blur::BlurShared;
use crate::image::{GpuImage, ImageRegistry, ImageShared, check_levels};
use crate::primitives::ImageId;
use crate::quad::QuadShared;
use crate::text_measurer::{FontFamilies, TextMeasurer};
use crate::window_surface::WindowSurface;

/// Falha ao criar a surface de uma segunda janela contra o `Adapter` já
/// escolhido pela primeira -- cenário de máquina com duas GPUs. Nunca
/// `panic` (ADR-0018): quem chama decide o que fazer, tipicamente avisar
/// pela superfície do ADR-0014.
#[derive(Debug)]
pub enum SurfaceError {
    /// A plataforma não sabe criar uma surface para esta janela.
    Unsupported,
    /// O `Adapter` da primeira janela não sabe apresentar nesta surface.
    Incompatible,
}

impl std::fmt::Display for SurfaceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SurfaceError::Unsupported => write!(f, "surface não suportada nesta plataforma"),
            SurfaceError::Incompatible => {
                write!(f, "surface incompatível com o adapter da primeira janela")
            }
        }
    }
}

impl std::error::Error for SurfaceError {}

pub struct GpuContext {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    pub(crate) quad_shared: QuadShared,
    /// Pipeline de imagem e o registro das texturas (ADR-0061 §2): do
    /// processo, uma textura para todas as janelas (RF-17.18).
    pub(crate) image_shared: ImageShared,
    pub(crate) images: ImageRegistry<GpuImage>,
    pub(crate) blit_shared: BlitShared,
    /// Pipeline do passe de desfoque (ADR-0068): do processo, um por formato.
    pub(crate) blur_shared: BlurShared,
    pub(crate) text_cache: glyphon::Cache,
    pub(crate) text_atlas: glyphon::TextAtlas,
    pub(crate) swash_cache: glyphon::SwashCache,
    pub(crate) text_measurer: TextMeasurer,
    /// RF-11.26/ADR-0001: `true` quando o adapter escolhido não tem
    /// aceleração de hardware -- ou porque a primeira tentativa não achou
    /// nenhum adapter compatível e uma segunda, com
    /// `force_fallback_adapter`, achou; ou porque a primeira já devolveu
    /// direto um adapter `DeviceType::Cpu` (algumas VMs expõem só isso, sem
    /// a primeira tentativa falhar). Consultado uma vez, no primeiro
    /// `GpuContext::new` do processo.
    software_rendering: bool,
}

/// Modo de composição alfa da surface. Janela opaca fica com o default do
/// `wgpu` (o que ela sempre usou). Janela transparente quer `PreMultiplied`
/// -- é o que o shader devolve (`quad.wgsl`). Windows (Vulkan/DX12 por HWND)
/// só oferece `Opaque` e `Inherit`: lá o `winit` liga a transparência do DWM
/// ao criar a janela e `Inherit` entrega o canal alfa premultiplicado a ele
/// (verificado ao vivo contra um fundo vermelho). Sem nenhum dos dois, cai
/// no default: o app segue opaco em vez de quebrar (quem chama pergunta
/// `WindowSurface::is_transparent`).
pub(crate) fn pick_alpha_mode(
    supported: &[wgpu::CompositeAlphaMode],
    transparent: bool,
    default: wgpu::CompositeAlphaMode,
) -> wgpu::CompositeAlphaMode {
    if !transparent {
        default
    } else if supported.contains(&wgpu::CompositeAlphaMode::PreMultiplied) {
        wgpu::CompositeAlphaMode::PreMultiplied
    } else if supported.contains(&wgpu::CompositeAlphaMode::Inherit) {
        wgpu::CompositeAlphaMode::Inherit
    } else {
        default
    }
}

/// Descritor da `Instance` do processo (ADR-0120).
///
/// Fora do Windows o display handle da janela entra na criação: é dele que o
/// `wgpu-hal` escolhe o display do EGL. Sem ele o backend GL cai no EGL
/// "surfaceless" e fica incompatível com a surface de X11 ou Wayland, de modo
/// que só um Vulkan (na prática o Lavapipe, em CPU) apresentava na janela. No
/// Windows (Vulkan/DX12) o handle não faz diferença e o descritor segue o de
/// `Instance::default()`, o caminho verificado ao vivo.
fn instance_descriptor<W>(window: &Arc<W>) -> wgpu::InstanceDescriptor
where
    W: HasDisplayHandle + Send + Sync + 'static,
{
    #[cfg(windows)]
    {
        let _ = window;
        wgpu::InstanceDescriptor::new_without_display_handle()
    }
    #[cfg(not(windows))]
    {
        wgpu::InstanceDescriptor::new_with_display_handle(Box::new(DisplayOwner(window.clone())))
    }
}

/// Dono do display handle de uma janela. O `wgpu` pede `Debug` do handle, e
/// não faz sentido exigi-lo de todo `W` que o chamador usa: o newtype só
/// delega `HasDisplayHandle`.
#[cfg(not(windows))]
struct DisplayOwner<W>(Arc<W>);

#[cfg(not(windows))]
impl<W> std::fmt::Debug for DisplayOwner<W> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DisplayOwner")
    }
}

#[cfg(not(windows))]
impl<W: HasDisplayHandle> HasDisplayHandle for DisplayOwner<W> {
    fn display_handle(&self) -> Result<wgpu::rwh::DisplayHandle<'_>, wgpu::rwh::HandleError> {
        self.0.display_handle()
    }
}

/// Preferência de energia do `request_adapter` (ADR-0120). O default do
/// `wgpu` (`None`) não ordena os adapters: vale a ordem dos backends, Vulkan
/// antes de GL, e um Vulkan em CPU (Lavapipe) ganhava da GPU integrada que só
/// fala GL (Intel Haswell, sem Vulkan completo). `LowPower` põe integrada,
/// depois discreta, e a CPU por último, o que é também o que um terminal
/// quer. No Windows segue `None`, como na verificação ao vivo.
fn power_preference() -> wgpu::PowerPreference {
    if cfg!(windows) {
        wgpu::PowerPreference::None
    } else {
        wgpu::PowerPreference::LowPower
    }
}

impl GpuContext {
    /// Cria o contexto do processo e a `WindowSurface` da primeira janela
    /// juntos -- o `Adapter` é escolhido compatível com a surface dela
    /// (ADR-0018) e reusado por qualquer janela seguinte.
    pub fn new<W>(
        window: Arc<W>,
        width: u32,
        height: u32,
        fonts: FontFamilies,
        transparent: bool,
    ) -> (Self, WindowSurface)
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        pollster::block_on(Self::new_async(window, width, height, fonts, transparent))
    }

    async fn new_async<W>(
        window: Arc<W>,
        width: u32,
        height: u32,
        fonts: FontFamilies,
        transparent: bool,
    ) -> (Self, WindowSurface)
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        // Windows, janela transparente: o swapchain DXGI direto do HWND só
        // oferece `Opaque`, e o Vulkan dos drivers atuais (AMD verificado)
        // também -- `[appearance.window] opacity` ficava sem efeito. O DX12
        // com swapchain de DirectComposition (`DxgiFromVisual`) oferece
        // `PreMultiplied`/`Inherit`. Sem adapter compatível, volta ao default.
        #[cfg(windows)]
        let preferred = if transparent {
            let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
            descriptor.backends = wgpu::Backends::DX12;
            descriptor.backend_options.dx12.presentation_system =
                wgpu::Dx12SwapchainKind::DxgiFromVisual;
            let instance = wgpu::Instance::new(descriptor);
            match instance.create_surface(window.clone()) {
                Ok(surface)
                    if instance
                        .request_adapter(&wgpu::RequestAdapterOptions {
                            compatible_surface: Some(&surface),
                            ..Default::default()
                        })
                        .await
                        .is_ok() =>
                {
                    Some((instance, surface))
                }
                _ => None,
            }
        } else {
            None
        };
        #[cfg(not(windows))]
        let preferred: Option<(wgpu::Instance, wgpu::Surface<'static>)> = None;
        let (instance, surface) = match preferred {
            Some(pair) => pair,
            None => {
                let instance = wgpu::Instance::new(instance_descriptor(&window));
                let surface = instance
                    .create_surface(window)
                    .expect("criação da surface wgpu falhou");
                (instance, surface)
            }
        };
        // ADR-0120: `power_preference()` mantém o Lavapipe/llvmpipe atrás de
        // qualquer GPU (integrada ou discreta) que apresente nesta surface.
        // RF-11.26/ADR-0001 (tabela de riscos: "driver GPU ruim / VM sem
        // aceleração ... wgpu cai para backend software; detectar e avisar
        // no primeiro start"): a primeira tentativa pede hardware; se ela
        // não achar nenhum adapter compatível, uma segunda pede
        // explicitamente o adapter de fallback (`force_fallback_adapter`,
        // ex. WARP no Windows, llvmpipe/SwiftShader em Vulkan/GL) antes de
        // desistir -- só essa segunda falhando é motivo de `panic`,
        // equivalente a "sem GPU e sem software nenhum", cenário sem
        // recuperação possível.
        let (adapter, used_fallback_request) = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: power_preference(),
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
        {
            Ok(adapter) => (adapter, false),
            Err(_) => {
                let adapter = instance
                    .request_adapter(&wgpu::RequestAdapterOptions {
                        compatible_surface: Some(&surface),
                        force_fallback_adapter: true,
                        ..Default::default()
                    })
                    .await
                    .expect("nenhum adapter wgpu, nem por hardware nem por fallback de software");
                (adapter, true)
            }
        };
        // Algumas VMs já devolvem um adapter `Cpu` na primeira tentativa,
        // sem ela precisar falhar -- os dois caminhos contam como "sem
        // aceleração" pro aviso do RF-11.26.
        let software_rendering =
            used_fallback_request || adapter.get_info().device_type == wgpu::DeviceType::Cpu;
        // `MemoryHints::Performance` (o default) faz o alocador reservar
        // blocos de 128 MB (device) + 64 MB (host) já na primeira textura; em
        // GPU integrada essa memória é RAM cobrada do processo (~190 MB a
        // mais, medido no Windows com Intel). Um terminal aloca poucas
        // texturas pequenas: blocos de 8/4 MB bastam.
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                memory_hints: wgpu::MemoryHints::MemoryUsage,
                ..Default::default()
            })
            .await
            .expect("falha ao criar device wgpu");

        let mut config = surface
            .get_default_config(&adapter, width.max(1), height.max(1))
            .expect("surface sem configuração padrão suportada pelo adapter");
        // Formato *Srgb faz a GPU reaplicar a curva sRGB em cima de valores
        // que já escrevemos em espaço sRGB (nossas cores vêm direto de hex
        // do design) -- dupla conversão que lava as cores escuras. Unorm
        // grava os bytes como pedimos, sem reinterpretar.
        config.format = config.format.remove_srgb_suffix();
        config.alpha_mode = pick_alpha_mode(
            &surface.get_capabilities(&adapter).alpha_modes,
            transparent,
            config.alpha_mode,
        );
        let format = config.format;
        surface.configure(&device, &config);

        let quad_shared = QuadShared::new(&device, format);
        let image_shared = ImageShared::new(&device, format, &quad_shared);
        let blit_shared = BlitShared::new(&device, format);
        let blur_shared = BlurShared::new(&device, format);
        let text_cache = glyphon::Cache::new(&device);
        // `ColorMode::Accurate` (o default de `TextAtlas::new`) faz o
        // glyphon decodificar a cor de todo glyph de sRGB pra linear antes
        // de desenhar -- a mesma dupla conversão do comentário acima, só
        // que dentro do próprio glyphon, e sem `remove_srgb_suffix` pra
        // consertar: nossas cores de texto também vêm direto de hex, sem
        // gestão de cor nenhuma. Escurecia todo texto (imperceptível nos
        // tons já claros do corpo do chrome) e apagava por completo o
        // tom esmaecido de item desabilitado (`#5c646f`, ~92,100,111):
        // decodificado, cai perto de (27,33,41) -- quase idêntico ao fundo
        // do popover/menu (`#1a1e25`, 26,30,37). `ColorMode::Web` é o que a
        // própria doc do glyphon recomenda pra "renderizar numa textura
        // linear que já contém cores em espaço sRGB" -- exatamente o nosso
        // caso: passa a cor adiante sem decodificar.
        let mut text_atlas = glyphon::TextAtlas::with_color_mode(
            &device,
            &queue,
            &text_cache,
            format,
            glyphon::ColorMode::Web,
        );
        let swash_cache = glyphon::SwashCache::new();
        let text_measurer = TextMeasurer::with_families(fonts);

        let window_surface = WindowSurface::new(
            &device,
            &queue,
            &text_cache,
            &mut text_atlas,
            &quad_shared,
            surface,
            config,
        );

        let gpu = Self {
            instance,
            adapter,
            device,
            queue,
            format,
            quad_shared,
            image_shared,
            images: ImageRegistry::new(),
            blit_shared,
            blur_shared,
            text_cache,
            text_atlas,
            swash_cache,
            text_measurer,
            software_rendering,
        };
        (gpu, window_surface)
    }

    /// Cria a `WindowSurface` de uma janela adicional, reusando `Adapter`,
    /// `Device` e atlas -- é o que evita duplicar VRAM por janela
    /// (ADR-0015, ADR-0018). Falha de compatibilidade devolve `Err`, nunca
    /// `panic`.
    pub fn create_window_surface<W>(
        &mut self,
        window: Arc<W>,
        width: u32,
        height: u32,
        transparent: bool,
    ) -> Result<WindowSurface, SurfaceError>
    where
        W: HasWindowHandle + HasDisplayHandle + Send + Sync + 'static,
    {
        let surface = self
            .instance
            .create_surface(window)
            .map_err(|_| SurfaceError::Unsupported)?;
        let mut config = surface
            .get_default_config(&self.adapter, width.max(1), height.max(1))
            .ok_or(SurfaceError::Incompatible)?;
        config.format = config.format.remove_srgb_suffix();
        if config.format != self.format {
            return Err(SurfaceError::Incompatible);
        }
        config.alpha_mode = pick_alpha_mode(
            &surface.get_capabilities(&self.adapter).alpha_modes,
            transparent,
            config.alpha_mode,
        );
        surface.configure(&self.device, &config);

        Ok(WindowSurface::new(
            &self.device,
            &self.queue,
            &self.text_cache,
            &mut self.text_atlas,
            &self.quad_shared,
            surface,
            config,
        ))
    }

    /// Maior lado de textura 2D que o `Device` aceita (ADR-0061 §2): o teto a
    /// que uma imagem é reduzida antes de [`Self::create_image`].
    pub fn max_texture_dimension_2d(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    /// Cria uma textura `Rgba8Unorm` de `width` x `height` e a registra
    /// (ADR-0061 §2). `levels` é a cadeia de mips em RGBA8, alfa reto: o
    /// nível 0 é a imagem (`width * height * 4` bytes), cada seguinte tem a
    /// metade do lado (piso 1), até no máximo 1x1. Uma textura serve a toda
    /// janela e a todo `Primitive::Image` que a nomear.
    ///
    /// # Panics
    ///
    /// Se a entrada for incoerente (lado zero ou acima de
    /// [`Self::max_texture_dimension_2d`], nenhum nível, nível com o tamanho
    /// errado): é erro de programação de quem chama, como um `PopClip` sem
    /// `PushClip`, e `porecatu-ui` já reduziu a imagem ao limite.
    pub fn create_image(&mut self, width: u32, height: u32, levels: &[&[u8]]) -> ImageId {
        if let Err(error) = check_levels(width, height, self.max_texture_dimension_2d(), levels) {
            panic!("create_image com entrada incoerente: {error:?}");
        }
        let image =
            self.image_shared
                .create_image(&self.device, &self.queue, width, height, levels);
        self.images.insert(image)
    }

    /// Solta a textura. `id` desconhecido ou já removido não faz nada; uma
    /// `Primitive::Image` que ainda o nomeie deixa de desenhar.
    pub fn remove_image(&mut self, id: ImageId) {
        self.images.remove(id);
    }

    /// O medidor de texto do processo (ADR-0018) -- `porecatu-ui` o usa
    /// para layout puro (cell metrics, e a barra de abas a partir da
    /// Etapa 3); o `prepare` do pipeline empresta o mesmo `FontSystem`
    /// dele, para nunca existirem dois carregando as cinco faces.
    pub fn text_measurer(&mut self) -> &mut TextMeasurer {
        &mut self.text_measurer
    }

    /// RF-11.26: `true` quando o processo abriu sem aceleração de GPU
    /// (ver o campo). Vale para a vida inteira do processo -- o adapter
    /// nunca troca depois de escolhido.
    pub fn software_rendering(&self) -> bool {
        self.software_rendering
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::CompositeAlphaMode as Mode;

    #[test]
    fn opaque_window_keeps_the_default_alpha_mode() {
        let supported = [Mode::Opaque, Mode::PreMultiplied];
        assert_eq!(
            pick_alpha_mode(&supported, false, Mode::Opaque),
            Mode::Opaque
        );
    }

    #[test]
    fn transparent_window_takes_premultiplied_when_supported() {
        let supported = [Mode::Opaque, Mode::PostMultiplied, Mode::PreMultiplied];
        assert_eq!(
            pick_alpha_mode(&supported, true, Mode::Opaque),
            Mode::PreMultiplied
        );
    }

    /// `PostMultiplied` espera cor reta e o shader devolve premultiplicada:
    /// melhor ficar opaco do que desenhar com a cor errada.
    #[test]
    fn transparent_window_takes_inherit_when_premultiplied_is_missing() {
        let supported = [Mode::Opaque, Mode::Inherit];
        assert_eq!(pick_alpha_mode(&supported, true, Mode::Auto), Mode::Inherit);
    }

    #[test]
    fn transparent_window_without_premultiplied_falls_back_to_the_default() {
        let supported = [Mode::Opaque, Mode::PostMultiplied];
        assert_eq!(
            pick_alpha_mode(&supported, true, Mode::Opaque),
            Mode::Opaque
        );
    }
}
