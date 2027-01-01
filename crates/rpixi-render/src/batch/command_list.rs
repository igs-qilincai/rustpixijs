//! Lists what would be recorded, so that debug builds notice when a render bundle should have been recorded again.

use std::ops::Range;

use wgpu::util::RenderEncoder;

#[derive(PartialEq)]
enum Command {
    BindGroup(u32, Option<wgpu::BindGroup>, Vec<u32>),
    Pipeline(wgpu::RenderPipeline),
    IndexBuffer(Slice, wgpu::IndexFormat),
    VertexBuffer(u32, Option<Slice>),
    DrawIndexed(Range<u32>, i32, Range<u32>),
}

/// A buffer, the offset and the size.
type Slice = (wgpu::Buffer, u64, u64);

fn slice_of(slice: wgpu::BufferSlice<'_>) -> Slice {
    (slice.buffer().clone(), slice.offset(), slice.size())
}

/// Two of them are equal if they have the same effect, apart from the content of the buffers.
#[derive(Default, PartialEq)]
pub(super) struct CommandList(Vec<Command>);

impl RenderEncoder<'_> for CommandList {
    fn set_bind_group(&mut self, index: u32, group: Option<&wgpu::BindGroup>, offsets: &[u32]) {
        let command = Command::BindGroup(index, group.cloned(), offsets.to_vec());
        self.0.push(command);
    }

    fn set_pipeline(&mut self, pipeline: &wgpu::RenderPipeline) {
        self.0.push(Command::Pipeline(pipeline.clone()));
    }

    fn set_index_buffer(&mut self, slice: wgpu::BufferSlice<'_>, format: wgpu::IndexFormat) {
        self.0.push(Command::IndexBuffer(slice_of(slice), format));
    }

    fn set_vertex_buffer(&mut self, slot: u32, slice: Option<wgpu::BufferSlice<'_>>) {
        self.0
            .push(Command::VertexBuffer(slot, slice.map(slice_of)));
    }

    fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        let command = Command::DrawIndexed(indices, base_vertex, instances);
        self.0.push(command);
    }

    fn draw(&mut self, _: Range<u32>, _: Range<u32>) {
        unimplemented!("batches have indices");
    }

    fn draw_indirect(&mut self, _: &wgpu::Buffer, _: u64) {
        unimplemented!("batches have indices");
    }

    fn draw_indexed_indirect(&mut self, _: &wgpu::Buffer, _: u64) {
        unimplemented!("the CPU knows all batches");
    }

    fn set_immediates(&mut self, _: u32, _: &[u8]) {
        unimplemented!("batches have bind groups");
    }
}
